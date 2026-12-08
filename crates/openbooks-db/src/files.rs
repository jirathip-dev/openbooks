use openbooks_core::{Check, DocumentId, FileId, OrgId, Schema, Shape, Tag};
use sqlx::{PgConnection, query, query_as, query_scalar};

use crate::audit::Record;
use crate::entries::field;
use crate::schema::refused;

const FILE_STATE: &str = "SELECT jsonb_build_object('holder', holder, 'held', held, 'name', name, 'tag', tag, \
     'size', size, 'check', checked)::text FROM ledger.file WHERE org_id = $1 AND file_id = $2::bigint";

/// A file by its id, without where the host stores it, as the audit log files it.
pub fn file_record(id: FileId) -> Record {
    let id = id.get().to_string();
    Record::new(format!("file:{id}"), FILE_STATE).text(&id)
}

/// The record a file is kept on: a document of any kind, an entry by its number, a contact by its code, or a record of the company's pack by its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holder {
    Document(DocumentId),
    Entry(String),
    Contact(String),
    Pack(String),
}

impl Holder {
    pub const KINDS: [&'static str; 4] = ["document", "entry", "contact", "pack"];

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Document(_) => "document",
            Self::Entry(_) => "entry",
            Self::Contact(_) => "contact",
            Self::Pack(_) => "pack",
        }
    }

    pub fn key(&self) -> String {
        match self {
            Self::Document(id) => id.get().to_string(),
            Self::Entry(key) | Self::Contact(key) | Self::Pack(key) => key.clone(),
        }
    }
}

impl std::fmt::Display for Holder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.kind(), self.key())
    }
}

/// A file as a list shows it: its id, name, tag, size in bytes and how it compares with its record, never its content or where it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub id: FileId,
    pub name: String,
    pub tag: Tag,
    pub size: i64,
    pub check: Check,
}

/// The next id a new file takes.
pub async fn next_id(db: &mut PgConnection) -> Result<FileId, sqlx::Error> {
    let id: i64 = query_scalar("SELECT nextval(pg_get_serial_sequence('ledger.file', 'file_id'))")
        .fetch_one(db)
        .await?;
    FileId::new(id).map_err(refused)
}

/// Whether the company has the record; a pack's record is the pack's to know.
pub async fn holds(db: &mut PgConnection, org: OrgId, holder: &Holder) -> Result<bool, sqlx::Error> {
    query_scalar(
        "SELECT CASE $2 \
         WHEN 'document' THEN EXISTS (SELECT 1 FROM ledger.document WHERE org_id = $1 AND document_id::text = $3) \
         WHEN 'entry' THEN EXISTS (SELECT 1 FROM ledger.entry WHERE org_id = $1 AND number = $3) \
         WHEN 'contact' THEN EXISTS (SELECT 1 FROM ledger.contact WHERE org_id = $1 AND code = $3) \
         ELSE $3 <> '' END",
    )
    .bind(org.get())
    .bind(holder.kind())
    .bind(holder.key())
    .fetch_one(db)
    .await
}

/// Keeps the file on the record, by the key the host's store gave its bytes.
pub async fn add(
    db: &mut PgConnection,
    org: OrgId,
    holder: &Holder,
    file: &Attachment,
    stored: &str,
) -> Result<(), sqlx::Error> {
    query(
        "INSERT INTO ledger.file (org_id, file_id, holder, held, name, tag, size, stored, checked) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(org.get())
    .bind(file.id.get())
    .bind(holder.kind())
    .bind(holder.key())
    .bind(&file.name)
    .bind(file.tag.as_str())
    .bind(file.size)
    .bind(stored)
    .bind(file.check.as_str())
    .execute(db)
    .await
    .map(drop)
}

/// Up to `limit` of the record's files by id, from just after `after`.
pub async fn files(
    db: &mut PgConnection,
    org: OrgId,
    holder: &Holder,
    after: Option<FileId>,
    limit: i64,
) -> Result<Vec<Attachment>, sqlx::Error> {
    let rows: Vec<(i64, String, String, i64, String)> = query_as(
        "SELECT file_id, name, tag, size, checked FROM ledger.file WHERE org_id = $1 AND holder = $2 AND held = $3 \
         AND ($4::bigint IS NULL OR file_id > $4) ORDER BY file_id LIMIT $5",
    )
    .bind(org.get())
    .bind(holder.kind())
    .bind(holder.key())
    .bind(after.map(FileId::get))
    .bind(limit)
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|(id, name, tag, size, check)| {
            Ok(Attachment {
                id: FileId::new(id).map_err(refused)?,
                name,
                tag: Tag::parse(&tag).map_err(refused)?,
                size,
                check: Check::parse(&check).map_err(refused)?,
            })
        })
        .collect()
}

/// The file's name, tag and the key the host's store keeps its bytes under, if the company has it.
pub async fn stored(
    db: &mut PgConnection,
    org: OrgId,
    id: FileId,
) -> Result<Option<(String, Tag, String)>, sqlx::Error> {
    let row: Option<(String, String, String)> =
        query_as("SELECT name, tag, stored FROM ledger.file WHERE org_id = $1 AND file_id = $2")
            .bind(org.get())
            .bind(id.get())
            .fetch_optional(db)
            .await?;
    row.map(|(name, tag, stored)| Ok((name, Tag::parse(&tag).map_err(refused)?, stored)))
        .transpose()
}

/// Gives the file another tag; whether any file was changed.
pub async fn retag(db: &mut PgConnection, org: OrgId, id: FileId, tag: Tag) -> Result<bool, sqlx::Error> {
    let done = query("UPDATE ledger.file SET tag = $3 WHERE org_id = $1 AND file_id = $2")
        .bind(org.get())
        .bind(id.get())
        .bind(tag.as_str())
        .execute(db)
        .await?;
    Ok(done.rows_affected() == 1)
}

impl Shape for Holder {
    fn schema() -> Schema {
        Schema::Object(vec![
            field(
                "kind",
                "What the file is kept on: a document, an entry, a contact or a record of the company's pack.",
                Schema::Words(Holder::KINDS.to_vec()),
            ),
            field(
                "key",
                "The document's id, the entry's number, the contact's code or the pack's own key for its record.",
                String::schema(),
            ),
        ])
    }
}

impl Shape for Attachment {
    fn schema() -> Schema {
        Schema::Object(vec![
            field("id", "The file's id.", FileId::schema()),
            field("name", "The file's name, as it was attached.", String::schema()),
            field("tag", "What the person attaching it said it is.", Tag::schema()),
            field(
                "size",
                "Its size in bytes.",
                Schema::Scalar(openbooks_core::Scalar::integer("int64", 0)),
            ),
            field("check", "How it compares with its record.", Check::schema()),
        ])
    }
}
