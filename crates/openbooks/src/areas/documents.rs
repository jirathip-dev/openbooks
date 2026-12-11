use std::marker::PhantomData;
use std::sync::Arc;

use openbooks_core::{
    BookKind, Currency, Date, DocumentId, DocumentState, Field, IdempotencyKey, Money, OrgId, Party, Rate, Refusal,
    Scalar, Schema, Shape, TaxPack, Word,
};
use openbooks_db::documents;
pub use openbooks_db::documents::{Document, Journal};
use openbooks_db::entries::{self, Line, Posting, Source};
use openbooks_db::{books, contacts, org};
use sqlx::PgConnection;

use crate::kernel::{Answer, pack_of};
use crate::openapi::text;
use crate::{Area, Ask, CheckedPosting, Error, Host, Openbooks, Operation, Page, Reply, Rule, Work};

pub(super) const AREA: Area = Area::of(&[
    Trade::DOCUMENT,
    Trade::PREVIEW,
    Trade::JOURNAL,
    Trade::APPROVE,
    Trade::VOID,
    Trade::DISCARD,
    Cash::DOCUMENT,
    Cash::PREVIEW,
    Cash::JOURNAL,
    Cash::APPROVE,
    Cash::VOID,
    Cash::DISCARD,
])
.serve(serve);

const KIND: &str = "journal";

impl Rule {
    pub const NO_SUCH_DOCUMENT: Self = Self::new("these routes have no document {}");
    pub const NOT_DRAFT: Self =
        Self::new("document {} is no draft: only a draft is changed, previewed, approved or discarded");
    pub const NOT_APPROVED: Self = Self::new("document {} is not approved: only an approved document is voided");
    pub const OTHER_FAMILY: Self = Self::new("a document in the {} book goes by the other family's routes");
}

/// A family of documents with its own routes and its own query, so one family's route never loads another's document.
pub trait Family: Send + Sync + 'static {
    const NAME: &'static str;
    const DOCUMENT: Operation;
    const PREVIEW: Operation;
    const JOURNAL: Operation;
    const APPROVE: Operation;
    const VOID: Operation;
    const DISCARD: Operation;

    fn holds(book: BookKind) -> bool;
}

/// Trade documents, in the books that move no cash: approving or voiding one can be proposed, so those two routes are tools.
#[derive(Debug, Clone, Copy)]
pub struct Trade;

/// Cash documents, in the receipts and payments books: they are approved and voided by hand only.
#[derive(Debug, Clone, Copy)]
pub struct Cash;

impl Family for Trade {
    const NAME: &'static str = "trade";
    const DOCUMENT: Operation = crate::closed_read!("trade.document", Word::Read, "Reads a trade document by its id, with its current legs.", {
        id: DocumentId = "The document's id.",
    } -> Document);
    const PREVIEW: Operation = crate::closed_read!("trade.preview", Word::Read, "Shows the exact entry approving a trade draft would post now, with the pack's tax lines, writing nothing.", {
        id: DocumentId = "The draft's id.",
    } -> Preview);
    const JOURNAL: Operation = crate::closed!("trade.journal", Word::Draft, "Drafts a journal in a book that moves no cash, or changes the trade draft with its id.", {
        id: Option<DocumentId> = "The draft to change; absent to add one.",
        journal: Journal = "What the journal says.",
    } -> DocumentId)
    .creates();
    const APPROVE: Operation = crate::write!("trade_approve", Word::Approve, "Approves a trade draft: numbers it from its kind's series, freezes its party and posts its entry under the same number.", {
        id: DocumentId = "The draft's id.",
    } -> String);
    const VOID: Operation = crate::write!("trade_void", Word::Approve, "Voids an approved trade document by reversing its entry; it keeps its number.", {
        id: DocumentId = "The document's id.",
        date: Date = "The day the reversal is dated.",
    } -> String);
    const DISCARD: Operation = crate::closed!("trade.discard", Word::Draft, "Discards a trade draft; it keeps no number.", {
        id: DocumentId = "The draft's id.",
    } -> ());

    fn holds(book: BookKind) -> bool {
        !Cash::holds(book)
    }
}

impl Family for Cash {
    const NAME: &'static str = "cash";
    const DOCUMENT: Operation = crate::closed_read!("cash.document", Word::Read, "Reads a cash document by its id, with its current legs.", {
        id: DocumentId = "The document's id.",
    } -> Document);
    const PREVIEW: Operation = crate::closed_read!("cash.preview", Word::Read, "Shows the exact entry approving a cash draft would post now, with the pack's tax lines, writing nothing.", {
        id: DocumentId = "The draft's id.",
    } -> Preview);
    const JOURNAL: Operation = crate::closed!("cash.journal", Word::Draft, "Drafts a journal in the receipts or payments book, or changes the cash draft with its id.", {
        id: Option<DocumentId> = "The draft to change; absent to add one.",
        journal: Journal = "What the journal says.",
    } -> DocumentId)
    .creates();
    const APPROVE: Operation = crate::closed!("cash.approve", Word::Approve, "Approves a cash draft by hand: numbers it from its kind's series, freezes its party and posts its entry under the same number.", {
        id: DocumentId = "The draft's id.",
    } -> String);
    const VOID: Operation = crate::closed!("cash.void", Word::Approve, "Voids an approved cash document by hand by reversing its entry; it keeps its number.", {
        id: DocumentId = "The document's id.",
        date: Date = "The day the reversal is dated.",
    } -> String);
    const DISCARD: Operation = crate::closed!("cash.discard", Word::Draft, "Discards a cash draft; it keeps no number.", {
        id: DocumentId = "The draft's id.",
    } -> ());

    fn holds(book: BookKind) -> bool {
        matches!(book, BookKind::Receipts | BookKind::Payments)
    }
}

/// What approving a draft would post now: its entry's book, day, memo and legs, and the tax lines its pack reckons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub book: BookKind,
    pub date: Date,
    pub memo: String,
    pub lines: Vec<Line>,
    pub tax: Vec<TaxAmount>,
}

/// One tax line a pack reckons on a document: its code, what it was reckoned on and the tax, in minor units of the base currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxAmount {
    pub code: String,
    pub taxable: i64,
    pub tax: i64,
}

impl Answer for DocumentId {
    fn store(&self) -> Option<String> {
        Some(self.get().to_string())
    }

    fn load(stored: Option<&str>) -> Result<Self, Error> {
        let id = stored.and_then(|s| s.parse().ok()).ok_or(Refusal::BAD_ID)?;
        Ok(DocumentId::new(id)?)
    }
}

async fn found<F: Family>(db: &mut PgConnection, org: OrgId, id: DocumentId) -> Result<Document, Error> {
    let found = documents::document(db, org, F::NAME, id).await?;
    found.ok_or_else(|| Rule::NO_SUCH_DOCUMENT.broken_by(id.get()))
}

async fn draft<F: Family>(db: &mut PgConnection, org: OrgId, id: DocumentId) -> Result<Document, Error> {
    let found = found::<F>(db, org, id).await?;
    if found.state.can_edit() {
        Ok(found)
    } else {
        Err(Rule::NOT_DRAFT.broken_by(id.get()))
    }
}

async fn party(db: &mut PgConnection, org: OrgId, contact: Option<&String>) -> Result<Party, Error> {
    let Some(code) = contact else {
        return Ok(Party {
            name: String::new(),
            tax_id: None,
        });
    };
    let found = contacts::contact_by(db, org, code, false).await?;
    let (contact, identity) = found.ok_or_else(|| Rule::NO_SUCH_CONTACT.broken_by(code))?;
    Ok(Party {
        name: contact.name,
        tax_id: identity.tax_id,
    })
}

async fn reckon(
    db: &mut PgConnection,
    org: OrgId,
    tax: &dyn TaxPack,
    journal: &Journal,
) -> Result<(CheckedPosting, Vec<TaxAmount>), Error> {
    let base = org::base_currency(db, org).await?.ok_or(Refusal::BAD_ID)?;
    let currency = Currency::new(&base, 0)?;
    let lines = journal.lines.iter().map(|l| openbooks_core::Line {
        amount: Money::new(l.base, currency),
        codes: Vec::new(),
    });
    let taxed = openbooks_core::Document {
        lines: lines.collect(),
        party: party(db, org, journal.contact.as_ref()).await?,
        date: journal.date,
        currency,
        rate: Rate::ONE,
    };
    let tax = tax.document_tax(&taxed)?.into_iter().map(|t| TaxAmount {
        code: t.code.to_owned(),
        taxable: t.taxable.minor(),
        tax: t.tax.minor(),
    });
    let posting = Posting {
        book: journal.book,
        date: journal.date,
        memo: journal.memo.clone(),
        lines: journal.lines.clone(),
    };
    Ok((CheckedPosting::check(db, org, posting).await?, tax.collect()))
}

async fn numbered(db: &mut PgConnection, org: OrgId, posting: &Posting) -> Result<String, Error> {
    let number = books::take_number(db, org, Some(KIND), Some(posting.book), posting.date).await?;
    number.ok_or_else(|| Rule::NO_SUCH_SERIES.broken_by(posting.book.as_str()))
}

async fn approve<F: Family>(
    db: &mut PgConnection,
    org: OrgId,
    tax: &dyn TaxPack,
    id: DocumentId,
) -> Result<String, Error> {
    let found = draft::<F>(db, org, id).await?;
    let (checked, _) = reckon(db, org, tax, &found.journal).await?;
    let number = numbered(db, org, checked.posting()).await?;
    entries::post(db, org, checked.posting(), &number, Source::default()).await?;
    documents::approve(db, org, id, &number).await?;
    Ok(number)
}

async fn void<F: Family>(db: &mut PgConnection, org: OrgId, id: DocumentId, on: Date) -> Result<String, Error> {
    let found = found::<F>(db, org, id).await?;
    let (Some(next), Some(number)) = (
        found.state.transition(openbooks_core::DocumentAction::Void),
        found.number,
    ) else {
        return Err(Rule::NOT_APPROVED.broken_by(id.get()));
    };
    let checked = CheckedPosting::reversing(db, org, &number, on).await?;
    let reversal = numbered(db, org, checked.posting()).await?;
    let from = Source {
        reverses: Some(&number),
        ..Source::default()
    };
    entries::post(db, org, checked.posting(), &reversal, from).await?;
    documents::set_state(db, org, id, next).await?;
    Ok(reversal)
}

/// One family's documents: drafting a journal, reading and previewing it, approving, voiding and discarding it, by that family's routes only.
pub struct Documents<'a, H, F>(&'a Openbooks<H>, PhantomData<F>);

impl<H: Host + 'static> Openbooks<H> {
    pub fn trade(&self) -> Documents<'_, H, Trade> {
        Documents(self, PhantomData)
    }

    pub fn cash(&self) -> Documents<'_, H, Cash> {
        Documents(self, PhantomData)
    }
}

impl<H: Host + 'static, F: Family> Documents<'_, H, F> {
    /// Adds a draft journal, or changes the draft with the id, and answers its id; sent again with its key, it adds one.
    pub async fn journal(
        &self,
        org: OrgId,
        id: Option<DocumentId>,
        journal: Journal,
        key: Option<IdempotencyKey>,
    ) -> Result<DocumentId, Error> {
        if !F::holds(journal.book) {
            return Err(Rule::OTHER_FAMILY.broken_by(journal.book.as_str()));
        }
        let detail = format!(
            "{} {} {}",
            id.map_or_else(|| "new".to_owned(), |id| id.get().to_string()),
            journal.book.as_str(),
            journal.date
        );
        let (adding, id) = if let Some(id) = id {
            (false, id)
        } else {
            let next = self.0.read(org, F::JOURNAL, |db| {
                Box::pin(async move { Ok(documents::next_id(db).await?) })
            });
            (true, next.await?)
        };
        let record = documents::document_record(id);
        self.0
            .write(org, F::JOURNAL, record, detail, key, move |db| {
                Box::pin(async move {
                    if adding {
                        documents::add(db, org, F::NAME, id, &journal).await?;
                    } else {
                        draft::<F>(db, org, id).await?;
                        documents::change(db, org, id, &journal).await?;
                    }
                    Ok(id)
                })
            })
            .await
    }

    /// The document with the id, if it is this family's.
    pub async fn document(&self, org: OrgId, id: DocumentId) -> Result<Document, Error> {
        self.0
            .read(org, F::DOCUMENT, move |db| {
                Box::pin(async move { found::<F>(db, org, id).await })
            })
            .await
    }

    /// The exact entry approving the draft would post now, every leg and the pack's tax lines; it writes nothing.
    pub async fn preview(&self, org: OrgId, id: DocumentId) -> Result<Preview, Error> {
        let packs = Arc::clone(&self.0.packs);
        self.0
            .read(org, F::PREVIEW, move |db| {
                Box::pin(async move {
                    let pack = pack_of(&packs, db, org).await?;
                    let found = draft::<F>(db, org, id).await?;
                    let (checked, tax) = reckon(db, org, pack.tax(), &found.journal).await?;
                    Ok(Preview::of(&checked, tax))
                })
            })
            .await
    }

    /// Approves the draft in one transaction: its number from its kind's series, its party frozen, its entry posted under that number, which it answers.
    pub async fn approve(&self, org: OrgId, id: DocumentId) -> Result<String, Error> {
        let packs = Arc::clone(&self.0.packs);
        let record = documents::document_record(id);
        self.0
            .write(org, F::APPROVE, record, id.get().to_string(), None, move |db| {
                Box::pin(async move {
                    let pack = pack_of(&packs, db, org).await?;
                    approve::<F>(db, org, pack.tax(), id).await
                })
            })
            .await
    }

    /// Voids the approved document by a reversal of its entry dated `on`, whose number it answers; the document keeps its own.
    pub async fn void(&self, org: OrgId, id: DocumentId, on: Date) -> Result<String, Error> {
        let record = documents::document_record(id);
        let detail = format!("{} on {on}", id.get());
        self.0
            .write(org, F::VOID, record, detail, None, move |db| {
                Box::pin(async move { void::<F>(db, org, id, on).await })
            })
            .await
    }

    /// Discards the draft; it took no number.
    pub async fn discard(&self, org: OrgId, id: DocumentId) -> Result<(), Error> {
        let record = documents::document_record(id);
        self.0
            .write(org, F::DISCARD, record, id.get().to_string(), None, move |db| {
                Box::pin(async move {
                    draft::<F>(db, org, id).await?;
                    Ok(documents::set_state(db, org, id, DocumentState::Discarded).await?)
                })
            })
            .await
    }
}

fn serve(ask: Ask<'_>) -> Work<'_, Reply> {
    Box::pin(answer(ask))
}

async fn answer(ask: Ask<'_>) -> Result<Reply, Error> {
    let number = match DocumentCall::of(&ask, Trade::APPROVE, Trade::VOID)? {
        DocumentCall::Approve(id) => approve::<Trade>(ask.db, ask.org, ask.tax, id).await?,
        DocumentCall::Void(id, on) => void::<Trade>(ask.db, ask.org, id, on).await?,
    };
    Ok(Reply::One(text(&number)))
}

pub(crate) enum DocumentCall {
    Approve(DocumentId),
    Void(DocumentId, Date),
}

impl DocumentCall {
    pub(crate) fn of(ask: &Ask<'_>, approve: Operation, void: Operation) -> Result<Self, Error> {
        let id = ask
            .argument("id")
            .and_then(|id| id.parse().ok())
            .ok_or(Refusal::BAD_ID)?;
        let id = DocumentId::new(id)?;
        if ask.tool == approve.name() {
            Ok(Self::Approve(id))
        } else if ask.tool == void.name() {
            Ok(Self::Void(id, Date::parse(ask.argument("date").unwrap_or_default())?))
        } else {
            Err(Error::NoSuchTool(ask.tool.to_owned()))
        }
    }
}

impl Preview {
    pub(crate) fn of(checked: &CheckedPosting, tax: Vec<TaxAmount>) -> Self {
        let posting = checked.posting().clone();
        Self {
            book: posting.book,
            date: posting.date,
            memo: posting.memo,
            lines: posting.lines,
            tax,
        }
    }
}

impl Shape for Preview {
    fn schema() -> Schema {
        Schema::Object(vec![
            field("book", "The one book the entry goes in.", BookKind::schema()),
            field("date", "The day it is dated.", Date::schema()),
            field("memo", "What it is for.", String::schema()),
            field(
                "lines",
                "Every leg, in order: a debit above zero and a credit below.",
                Page::<Line>::schema(),
            ),
            field(
                "tax",
                "The tax lines the company's pack reckons on the document.",
                Page::<TaxAmount>::schema(),
            ),
        ])
    }
}

impl Shape for TaxAmount {
    fn schema() -> Schema {
        let minor = || {
            Schema::Scalar(Scalar {
                minimum: None,
                ..Scalar::integer("int64", 0)
            })
        };
        Schema::Object(vec![
            field("code", "The tax's code in the company's pack.", String::schema()),
            field(
                "taxable",
                "What it was reckoned on, in minor units of the base currency.",
                minor(),
            ),
            field("tax", "The tax, in minor units of the base currency.", minor()),
        ])
    }
}

fn field(name: &'static str, about: &'static str, schema: Schema) -> Field {
    Field { name, about, schema }
}
