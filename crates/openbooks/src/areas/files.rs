use openbooks_core::{Check, FileId, IdempotencyKey, Never, OrgId, Readable, Refusal, Schema, Shape, Tag, Word};
use openbooks_db::files;
pub use openbooks_db::files::{Attachment, Holder};

use crate::kernel::{Answer, PAGE, paged};
use crate::{Area, Error, Host, Openbooks, Operation, Page, Rule};

pub(super) const AREA: Area = Area::of(&[FILES, ADD, FETCH, RETAG]);

impl Rule {
    pub const NO_SUCH_HOLDER: Self = Self::new("the company has no {} to keep a file on");
    pub const NO_SUCH_FILE: Self = Self::new("the company has no file {}");
    pub const NAMELESS_FILE: Self = Self::new("a file has a name");
}

const FILES: Operation = crate::closed_read!("files", Word::Read, "Lists the files kept on a record by name, tag, size and check, a page at a time.", {
    holder: Holder = "The record the files are kept on.",
    after: Option<FileId> = "The cursor from the last page's next; absent for the first page.",
} -> Page<Attachment>);

const ADD: Operation = crate::closed!("file.add", Word::Draft, "Keeps a file on a record by hand, with the tag the person attaching it chose.", {
    holder: Holder = "The record to keep it on.",
    name: String = "The file's name.",
    tag: Tag = "What it is: a business paper, or a filed return, a personal paper or other, which are never read.",
    content: Vec<u8> = "The file's bytes.",
} -> FileId)
.creates();

const FETCH: Operation = crate::closed_read!("file.fetch", Word::Read, "Hands a person a file's bytes by hand.", {
    id: FileId = "The file's id.",
} -> Stored);

const RETAG: Operation = crate::closed!("file.tag", Word::Draft, "Gives a file another tag from the fixed list, by hand.", {
    id: FileId = "The file's id.",
    tag: Tag = "Its new tag.",
} -> ());

/// A file as a person fetches it: its name, tag and bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub name: String,
    pub tag: Tag,
    pub bytes: Vec<u8>,
}

impl Stored {
    /// The file as the one type an extractor takes; a closed one is refused.
    pub fn readable(self) -> Result<Readable, Refusal> {
        Readable::new(self.tag, self.name, self.bytes)
    }
}

impl Answer for FileId {
    fn store(&self) -> Option<String> {
        Some(self.get().to_string())
    }

    fn load(stored: Option<&str>) -> Result<Self, Error> {
        let id = stored.and_then(|s| s.parse().ok()).ok_or(Refusal::BAD_ID)?;
        Ok(FileId::new(id)?)
    }
}

/// The files kept on the company's records, each by hand: added, listed, fetched and re-tagged.
pub struct Attachments<'a, H>(&'a Openbooks<H>);

impl<H: Host + 'static> Openbooks<H> {
    pub fn files(&self) -> Attachments<'_, H> {
        Attachments(self)
    }
}

impl<H: Host + 'static> Attachments<'_, H> {
    /// Keeps the bytes in the host's store and the file on the record, and answers its id; sent again with its key, it keeps one.
    pub async fn add(
        &self,
        org: OrgId,
        holder: Holder,
        name: String,
        tag: Tag,
        bytes: Vec<u8>,
        key: Option<IdempotencyKey>,
    ) -> Result<FileId, Error> {
        if name.trim().is_empty() {
            return Err(Rule::NAMELESS_FILE.broken());
        }
        let size = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
        let detail = format!("{holder} {} {size} {name}", tag.as_str());
        let held = holder.clone();
        let id = self.0.read(org, ADD, move |db| {
            Box::pin(async move {
                if !files::holds(db, org, &held).await? {
                    return Err(Rule::NO_SUCH_HOLDER.broken_by(held));
                }
                Ok(files::next_id(db).await?)
            })
        });
        let id = id.await?;
        let stored = self.0.host().files().put(&name, bytes).await?;
        self.0
            .write(org, ADD, files::file_record(id), detail, key, move |db| {
                Box::pin(async move {
                    let file = Attachment {
                        id,
                        name,
                        tag,
                        size,
                        check: Check::Unread,
                    };
                    files::add(db, org, &holder, &file, &stored).await?;
                    Ok(id)
                })
            })
            .await
    }

    /// The record's files, a page at a time: name, tag, size and check, never their content or where they are stored.
    pub async fn files(&self, org: OrgId, holder: Holder, after: Option<FileId>) -> Result<Page<Attachment>, Error> {
        self.0
            .read(org, FILES, move |db| {
                Box::pin(async move {
                    let found = files::files(db, org, &holder, after, i64::from(PAGE) + 1).await?;
                    Ok(paged(found, |f| f.id.get().to_string()))
                })
            })
            .await
    }

    /// The file's name, tag and bytes from the host's store, for a person.
    pub async fn fetch(&self, org: OrgId, id: FileId) -> Result<Stored, Error> {
        let found = self
            .0
            .read(org, FETCH, move |db| {
                Box::pin(async move { Ok(files::stored(db, org, id).await?) })
            })
            .await?;
        let (name, tag, stored) = found.ok_or_else(|| Rule::NO_SUCH_FILE.broken_by(id.get()))?;
        let bytes = self.0.host().files().get(&stored).await?;
        Ok(Stored { name, tag, bytes })
    }

    /// Gives the file another tag, which sets whether it may be read.
    pub async fn retag(&self, org: OrgId, id: FileId, tag: Tag) -> Result<(), Error> {
        let detail = format!("{} {}", id.get(), tag.as_str());
        self.0
            .write(org, RETAG, files::file_record(id), detail, None, move |db| {
                Box::pin(async move {
                    if files::retag(db, org, id, tag).await? {
                        Ok(())
                    } else {
                        Err(Rule::NO_SUCH_FILE.broken_by(id.get()))
                    }
                })
            })
            .await
    }
}

impl Shape for Stored {
    fn schema() -> Schema {
        Schema::Object(vec![
            openbooks_core::Field {
                name: "name",
                about: "The file's name, as it was attached.",
                schema: String::schema(),
            },
            openbooks_core::Field {
                name: "tag",
                about: "What the person attaching it said it is.",
                schema: Tag::schema(),
            },
            openbooks_core::Field {
                name: "content",
                about: "The file's bytes, for a person only.",
                schema: Never::<Vec<u8>>::schema(),
            },
        ])
    }
}
