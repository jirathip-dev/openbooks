use openbooks_core::{BookKind, Date, DocumentId, DocumentState, OrgId, Page, Schema, Shape};
use sqlx::{PgConnection, query, query_as, query_scalar};

use crate::audit::Record;
use crate::entries::{Line, day_of, field};
use crate::schema::refused;

const DOCUMENT_STATE: &str = "SELECT jsonb_build_object('family', d.family, 'kind', d.kind, 'state', d.state, \
     'number', d.number, 'book', d.book, 'date', d.document_date, 'memo', d.memo, 'contact', d.contact, \
     'party', jsonb_build_object('name', d.party_name, 'tax_id', d.party_tax_id), 'lines', (SELECT jsonb_agg(jsonb_build_object(\
     'account', l.account, 'contact', l.contact, 'currency', l.currency, 'amount', l.amount_minor, \
     'base', l.base_minor, 'dimensions', jsonb_build_array(l.slot1, l.slot2, l.slot3)) ORDER BY l.line_no) \
     FROM ledger.document_line l WHERE l.org_id = d.org_id AND l.document_id = d.document_id \
     AND l.revision = d.revision))::text FROM ledger.document d WHERE d.org_id = $1 AND d.document_id = $2::bigint";

/// A document by its id, with its current lines, as the audit log files it.
pub fn document_record(id: DocumentId) -> Record {
    let id = id.get().to_string();
    Record::new(format!("document:{id}"), DOCUMENT_STATE).text(&id)
}

/// The journal kind: a manual entry's one book, its day, memo and party, and its legs as the entry will carry them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Journal {
    pub book: BookKind,
    pub date: Date,
    pub memo: String,
    pub contact: Option<String>,
    pub lines: Vec<Line>,
}

/// A document of one family: its id, state, the number approval gave it, the party's name as approval froze it, and its journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub id: DocumentId,
    pub state: DocumentState,
    pub number: Option<String>,
    pub party: Option<String>,
    pub journal: Journal,
}

/// The next id a new document takes.
pub async fn next_id(db: &mut PgConnection) -> Result<DocumentId, sqlx::Error> {
    let id: i64 = query_scalar("SELECT nextval(pg_get_serial_sequence('ledger.document', 'document_id'))")
        .fetch_one(db)
        .await?;
    DocumentId::new(id).map_err(refused)
}

/// Adds a draft journal of the family under the id.
pub async fn add(
    db: &mut PgConnection,
    org: OrgId,
    family: &str,
    id: DocumentId,
    journal: &Journal,
) -> Result<(), sqlx::Error> {
    query(
        "INSERT INTO ledger.document (org_id, document_id, family, kind, book, document_date, memo, contact) \
         VALUES ($1, $2, $3, 'journal', $4, $5::date, $6, $7)",
    )
    .bind(org.get())
    .bind(id.get())
    .bind(family)
    .bind(journal.book.as_str())
    .bind(journal.date.to_string())
    .bind(&journal.memo)
    .bind(&journal.contact)
    .execute(&mut *db)
    .await?;
    add_lines(db, org, id, 1, &journal.lines).await
}

/// Changes a draft's journal: its lines go in as a new revision, so none is ever removed.
pub async fn change(db: &mut PgConnection, org: OrgId, id: DocumentId, journal: &Journal) -> Result<(), sqlx::Error> {
    let revision: i32 = query_scalar(
        "UPDATE ledger.document SET book = $3, document_date = $4::date, memo = $5, contact = $6, \
         revision = revision + 1 WHERE org_id = $1 AND document_id = $2 RETURNING revision",
    )
    .bind(org.get())
    .bind(id.get())
    .bind(journal.book.as_str())
    .bind(journal.date.to_string())
    .bind(&journal.memo)
    .bind(&journal.contact)
    .fetch_one(&mut *db)
    .await?;
    add_lines(db, org, id, revision, &journal.lines).await
}

async fn add_lines(
    db: &mut PgConnection,
    org: OrgId,
    id: DocumentId,
    revision: i32,
    lines: &[Line],
) -> Result<(), sqlx::Error> {
    for (n, line) in (1_i32..).zip(lines) {
        let [one, two, three] = &line.dimensions;
        query(
            "INSERT INTO ledger.document_line (org_id, document_id, revision, line_no, account, contact, currency, \
             amount_minor, base_minor, slot1, slot2, slot3) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(org.get())
        .bind(id.get())
        .bind(revision)
        .bind(n)
        .bind(&line.account)
        .bind(&line.contact)
        .bind(&line.currency)
        .bind(line.amount)
        .bind(line.base)
        .bind(one)
        .bind(two)
        .bind(three)
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

type Row = (
    String,
    Option<String>,
    Option<String>,
    String,
    i32,
    i32,
    i32,
    String,
    Option<String>,
);

type LineRow = (
    String,
    Option<String>,
    String,
    i64,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// The journal of the family with the id, with its current lines; none for another family's or another kind.
pub async fn document(
    db: &mut PgConnection,
    org: OrgId,
    family: &str,
    id: DocumentId,
) -> Result<Option<Document>, sqlx::Error> {
    let row: Option<Row> = query_as(
        "SELECT state, number, party_name, book, extract(year FROM document_date)::int, \
         extract(month FROM document_date)::int, extract(day FROM document_date)::int, memo, contact \
         FROM ledger.document WHERE org_id = $1 AND family = $2 AND document_id = $3 AND kind = 'journal'",
    )
    .bind(org.get())
    .bind(family)
    .bind(id.get())
    .fetch_optional(&mut *db)
    .await?;
    let Some((state, number, party, book, year, month, day, memo, contact)) = row else {
        return Ok(None);
    };
    let lines: Vec<LineRow> = query_as(
        "SELECT l.account, l.contact, l.currency, l.amount_minor, l.base_minor, l.slot1, l.slot2, l.slot3 \
         FROM ledger.document_line l JOIN ledger.document d USING (org_id, document_id, revision) \
         WHERE l.org_id = $1 AND l.document_id = $2 ORDER BY l.line_no",
    )
    .bind(org.get())
    .bind(id.get())
    .fetch_all(db)
    .await?;
    let lines = lines
        .into_iter()
        .map(|(account, contact, currency, amount, base, one, two, three)| Line {
            account,
            contact,
            currency,
            amount,
            base,
            dimensions: [one, two, three],
        });
    let journal = Journal {
        book: BookKind::parse(&book).map_err(refused)?,
        date: day_of(year, month, day)?,
        memo,
        contact,
        lines: lines.collect(),
    };
    Ok(Some(Document {
        id,
        state: DocumentState::parse(&state).map_err(refused)?,
        number,
        party,
        journal,
    }))
}

/// Marks a draft approved under the number its entry was posted with, and freezes its party's name and tax id.
pub async fn approve(db: &mut PgConnection, org: OrgId, id: DocumentId, number: &str) -> Result<(), sqlx::Error> {
    query(
        "UPDATE ledger.document d SET state = 'approved', number = $3, \
         entry_id = (SELECT entry_id FROM ledger.entry WHERE org_id = $1 AND number = $3), \
         party_name = c.name, party_tax_id = c.tax_id FROM ledger.document s \
         LEFT JOIN ledger.contact c ON c.org_id = s.org_id AND c.code = s.contact \
         WHERE s.org_id = $1 AND s.document_id = $2 AND d.org_id = s.org_id AND d.document_id = s.document_id",
    )
    .bind(org.get())
    .bind(id.get())
    .bind(number)
    .execute(db)
    .await
    .map(drop)
}

/// Moves the document to the state: a draft discarded, or an approved one void.
pub async fn set_state(
    db: &mut PgConnection,
    org: OrgId,
    id: DocumentId,
    state: DocumentState,
) -> Result<(), sqlx::Error> {
    query("UPDATE ledger.document SET state = $3 WHERE org_id = $1 AND document_id = $2")
        .bind(org.get())
        .bind(id.get())
        .bind(state.as_str())
        .execute(db)
        .await
        .map(drop)
}

impl Shape for Journal {
    fn schema() -> Schema {
        Schema::Object(vec![
            field("book", "The one book its entry goes in.", BookKind::schema()),
            field("date", "The day it is dated.", Date::schema()),
            field("memo", "What it is for.", String::schema()),
            field(
                "contact",
                "The code of the contact it is with, frozen as its party on approval.",
                Option::<String>::schema(),
            ),
            field(
                "lines",
                "Its legs, in order, as one page with no next.",
                Page::<Line>::schema(),
            ),
        ])
    }
}

impl Shape for Document {
    fn schema() -> Schema {
        let maybe = Option::<String>::schema;
        Schema::Object(vec![
            field("id", "The document's id.", DocumentId::schema()),
            field("state", "Where it is in its life.", DocumentState::schema()),
            field(
                "number",
                "The number approval gave it and its entry; a void one keeps it.",
                maybe(),
            ),
            field("party", "Its party's name, frozen on approval.", maybe()),
            field("journal", "What it says.", Journal::schema()),
        ])
    }
}
