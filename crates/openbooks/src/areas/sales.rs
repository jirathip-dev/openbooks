use std::sync::Arc;

use openbooks_core::{
    BookKind, Currency, Date, DocumentId, DocumentState, Due, IdempotencyKey, Money, OrgId, Party, Rate, Refusal,
    SaleKind, TaxPack, Word,
};
use openbooks_db::entries::{self, Line, Posting, Source};
use openbooks_db::sales;
pub use openbooks_db::sales::{Sale, SaleDocument, SaleLine};
use openbooks_db::{books, chart, contacts, documents, org};
use sqlx::PgConnection;

use crate::kernel::pack_of;
use crate::openapi::text;
use crate::{
    Area, Ask, CheckedPosting, DocumentCall, Error, Host, Openbooks, Operation, Preview, Reply, Rule, TaxAmount, Work,
};

pub(super) const AREA: Area = Area::of(&[
    DOCUMENT,
    PREVIEW,
    INVOICE,
    CREDIT_NOTE,
    DEBIT_NOTE,
    APPROVE,
    VOID,
    DISCARD,
])
.serve(serve);

impl Rule {
    pub const NO_ROLE_ACCOUNT: Self = Self::new("no account plays the role {} on the document's day");
    pub const LINE_NOT_ABOVE_ZERO: Self = Self::new("a sales line's amount is above zero, not {}");
    pub const NOT_AN_OPEN_INVOICE: Self =
        Self::new("document {} is no approved invoice to the note's customer: a note refers to one");
    pub const OVER_OPEN: Self = Self::new("the credit note is over the {} still open on its invoice");
    pub const NOTES_STAND: Self = Self::new("invoice {} has approved notes against it: void them first");
}

const DOCUMENT: Operation = crate::closed_read!("sales.document", Word::Read, "Reads a sales document by its id, with its current lines.", {
    id: DocumentId = "The document's id.",
} -> SaleDocument);
const PREVIEW: Operation = crate::closed_read!("sales.preview", Word::Read, "Shows the exact entry approving a sales draft would post now, with the pack's tax lines, writing nothing.", {
    id: DocumentId = "The draft's id.",
} -> Preview);
const INVOICE: Operation =
    crate::closed!("sales.invoice", Word::Draft, "Drafts an invoice, or changes the invoice draft with its id.", {
    id: Option<DocumentId> = "The draft to change; absent to add one.",
    sale: Sale = "What the invoice says.",
} -> DocumentId)
    .creates();
const CREDIT_NOTE: Operation = crate::closed!("sales.credit_note", Word::Draft, "Drafts a credit note, which lowers what a customer owes, or changes the credit note draft with its id.", {
    id: Option<DocumentId> = "The draft to change; absent to add one.",
    reference: Option<DocumentId> = "The approved invoice it credits, which it may not take over what is open; absent for none.",
    sale: Sale = "What the note says.",
} -> DocumentId)
.creates();
const DEBIT_NOTE: Operation = crate::closed!("sales.debit_note", Word::Draft, "Drafts a debit note, which raises what a customer owes, or changes the debit note draft with its id.", {
    id: Option<DocumentId> = "The draft to change; absent to add one.",
    reference: Option<DocumentId> = "The approved invoice it adds to; absent for none.",
    sale: Sale = "What the note says.",
} -> DocumentId)
.creates();
const APPROVE: Operation = crate::write!("sales_approve", Word::Approve, "Approves a sales draft: numbers it from its kind's series, freezes its party and posts its entry, with the pack's tax lines, in the sales book under the same number.", {
    id: DocumentId = "The draft's id.",
} -> String);
const VOID: Operation = crate::write!("sales_void", Word::Approve, "Voids an approved sales document by reversing its entry; it keeps its number.", {
    id: DocumentId = "The document's id.",
    date: Date = "The day the reversal is dated.",
} -> String);
const DISCARD: Operation = crate::closed!("sales.discard", Word::Draft, "Discards a sales draft; it keeps no number.", {
    id: DocumentId = "The draft's id.",
} -> ());

fn tax_role(due: Due) -> &'static str {
    match due {
        Due::Document => "added_tax",
        Due::Settlement => "added_tax_undue",
    }
}

async fn found(db: &mut PgConnection, org: OrgId, id: DocumentId) -> Result<SaleDocument, Error> {
    let found = sales::sale(db, org, id).await?;
    found.ok_or_else(|| Rule::NO_SUCH_DOCUMENT.broken_by(id.get()))
}

async fn draft(db: &mut PgConnection, org: OrgId, id: DocumentId) -> Result<SaleDocument, Error> {
    let found = found(db, org, id).await?;
    if found.state.can_edit() {
        Ok(found)
    } else {
        Err(Rule::NOT_DRAFT.broken_by(id.get()))
    }
}

async fn referable(db: &mut PgConnection, org: OrgId, reference: DocumentId, contact: &str) -> Result<(), Error> {
    let invoice = sales::sale(db, org, reference).await?;
    let open = invoice.is_some_and(|i| {
        i.kind == SaleKind::Invoice && i.state == DocumentState::Approved && i.sale.contact == contact
    });
    if open {
        Ok(())
    } else {
        Err(Rule::NOT_AN_OPEN_INVOICE.broken_by(reference.get()))
    }
}

async fn role_account(db: &mut PgConnection, org: OrgId, role: &str, on: Date) -> Result<String, Error> {
    let roles = chart::roles_on(db, org, on).await?;
    let found = roles.into_iter().find(|r| r.role == role).map(|r| r.account);
    found.ok_or_else(|| Rule::NO_ROLE_ACCOUNT.broken_by(role))
}

async fn party(db: &mut PgConnection, org: OrgId, code: &str) -> Result<Party, Error> {
    let found = contacts::contact_by(db, org, code, false).await?;
    let (contact, identity) = found.ok_or_else(|| Rule::NO_SUCH_CONTACT.broken_by(code))?;
    Ok(Party {
        name: contact.name,
        tax_id: identity.tax_id,
    })
}

fn leg(account: String, contact: Option<String>, currency: &str, base: i64, dimensions: [Option<String>; 3]) -> Line {
    Line {
        account,
        contact,
        currency: currency.to_owned(),
        amount: base,
        base,
        dimensions,
    }
}

async fn taxed(
    db: &mut PgConnection,
    org: OrgId,
    sale: &Sale,
    currency: Currency,
) -> Result<openbooks_core::Document, Error> {
    if let Some(line) = sale.lines.iter().find(|l| l.amount <= 0) {
        return Err(Rule::LINE_NOT_ABOVE_ZERO.broken_by(line.amount));
    }
    let lines = sale.lines.iter().map(|l| openbooks_core::Line {
        amount: Money::new(l.amount, currency),
        codes: l.codes.clone(),
    });
    Ok(openbooks_core::Document {
        lines: lines.collect(),
        party: party(db, org, &sale.contact).await?,
        date: sale.date,
        currency,
        rate: Rate::ONE,
    })
}

async fn within_open(db: &mut PgConnection, org: OrgId, found: &SaleDocument, total: i64) -> Result<(), Error> {
    let Some(reference) = found.reference else {
        return Ok(());
    };
    referable(db, org, reference, &found.sale.contact).await?;
    let open = sales::open_on(db, org, reference).await?;
    if found.kind == SaleKind::CreditNote && total > open {
        return Err(Rule::OVER_OPEN.broken_by(open));
    }
    Ok(())
}

async fn reckon(
    db: &mut PgConnection,
    org: OrgId,
    tax: &dyn TaxPack,
    found: &SaleDocument,
) -> Result<(CheckedPosting, Vec<TaxAmount>), Error> {
    let sale = &found.sale;
    let base = org::base_currency(db, org).await?.ok_or(Refusal::BAD_ID)?;
    let taxed = taxed(db, org, sale, Currency::new(&base, 0)?).await?;
    let reckoned = tax.document_tax(&taxed)?;
    let line_amounts: Vec<i64> = sale.lines.iter().map(|l| l.amount).collect();
    let tax_amounts: Vec<i64> = reckoned.iter().map(|t| t.tax.minor()).collect();
    let signed = openbooks_core::sale_posting_legs(found.kind, &line_amounts, &tax_amounts)?;
    let receivable_minor = signed.first().copied().ok_or(Refusal::OVERFLOW)?;
    let total = found
        .kind
        .sign()
        .checked_mul(receivable_minor)
        .ok_or(Refusal::OVERFLOW)?;
    within_open(db, org, found, total).await?;
    let receivable = role_account(db, org, "receivables", sale.date).await?;
    let mut lines = Vec::with_capacity(signed.len());
    lines.push(leg(
        receivable,
        Some(sale.contact.clone()),
        &base,
        receivable_minor,
        [None, None, None],
    ));
    let mut rest = signed.iter().skip(1).copied();
    for l in &sale.lines {
        let minor = rest.next().ok_or(Refusal::OVERFLOW)?;
        lines.push(leg(l.account.clone(), None, &base, minor, l.dimensions.clone()));
    }
    for t in &reckoned {
        let code = tax.added().iter().find(|c| c.code == t.code);
        let due = code.ok_or(Refusal::UNKNOWN_TAX_CODE)?.due;
        let account = role_account(db, org, tax_role(due), sale.date).await?;
        let minor = rest.next().ok_or(Refusal::OVERFLOW)?;
        lines.push(leg(account, None, &base, minor, [None, None, None]));
    }
    let posting = Posting {
        book: BookKind::Sales,
        date: sale.date,
        memo: sale.memo.clone(),
        lines,
    };
    let amounts = reckoned.iter().map(|t| TaxAmount {
        code: t.code.to_owned(),
        taxable: t.taxable.minor(),
        tax: t.tax.minor(),
    });
    Ok((CheckedPosting::check(db, org, posting).await?, amounts.collect()))
}

async fn numbered(db: &mut PgConnection, org: OrgId, kind: Option<SaleKind>, on: Date) -> Result<String, Error> {
    let kind = kind.map(SaleKind::as_str);
    let number = books::take_number(db, org, kind, Some(BookKind::Sales), on).await?;
    number.ok_or_else(|| Rule::NO_SUCH_SERIES.broken_by(BookKind::Sales.as_str()))
}

async fn approve(db: &mut PgConnection, org: OrgId, tax: &dyn TaxPack, id: DocumentId) -> Result<String, Error> {
    let found = draft(db, org, id).await?;
    let (checked, _) = reckon(db, org, tax, &found).await?;
    let number = numbered(db, org, Some(found.kind), found.sale.date).await?;
    entries::post(db, org, checked.posting(), &number, Source::default()).await?;
    documents::approve(db, org, id, &number).await?;
    Ok(number)
}

async fn void(db: &mut PgConnection, org: OrgId, id: DocumentId, on: Date) -> Result<String, Error> {
    let found = found(db, org, id).await?;
    let (Some(next), Some(number)) = (
        found.state.transition(openbooks_core::DocumentAction::Void),
        found.number,
    ) else {
        return Err(Rule::NOT_APPROVED.broken_by(id.get()));
    };
    if sales::noted(db, org, id).await? {
        return Err(Rule::NOTES_STAND.broken_by(id.get()));
    }
    let checked = CheckedPosting::reversing(db, org, &number, on).await?;
    let reversal = numbered(db, org, None, on).await?;
    let from = Source {
        reverses: Some(&number),
        ..Source::default()
    };
    entries::post(db, org, checked.posting(), &reversal, from).await?;
    documents::set_state(db, org, id, next).await?;
    Ok(reversal)
}

/// Sales documents: drafting an invoice, a credit note or a debit note, reading and previewing one, and approving, voiding or discarding it.
pub struct Sales<'a, H>(&'a Openbooks<H>);

impl<H: Host + 'static> Openbooks<H> {
    pub fn sales(&self) -> Sales<'_, H> {
        Sales(self)
    }
}

impl<H: Host + 'static> Sales<'_, H> {
    async fn draft(
        &self,
        org: OrgId,
        kind: SaleKind,
        id: Option<DocumentId>,
        reference: Option<DocumentId>,
        sale: Sale,
        key: Option<IdempotencyKey>,
    ) -> Result<DocumentId, Error> {
        let op = match kind {
            SaleKind::Invoice => INVOICE,
            SaleKind::CreditNote => CREDIT_NOTE,
            SaleKind::DebitNote => DEBIT_NOTE,
        };
        let detail = format!(
            "{} {} {}",
            id.map_or_else(|| "new".to_owned(), |id| id.get().to_string()),
            sale.contact,
            sale.date
        );
        let (adding, id) = if let Some(id) = id {
            (false, id)
        } else {
            let next = self
                .0
                .read(org, op, |db| Box::pin(async move { Ok(documents::next_id(db).await?) }));
            (true, next.await?)
        };
        let record = sales::sale_record(id);
        self.0
            .write(org, op, record, detail, key, move |db| {
                Box::pin(async move {
                    if let Some(reference) = reference {
                        referable(db, org, reference, &sale.contact).await?;
                    }
                    if adding {
                        sales::add(db, org, kind, id, reference, &sale).await?;
                    } else {
                        let found = draft(db, org, id).await?;
                        if found.kind != kind {
                            return Err(Rule::NO_SUCH_DOCUMENT.broken_by(id.get()));
                        }
                        sales::change(db, org, id, reference, &sale).await?;
                    }
                    Ok(id)
                })
            })
            .await
    }

    /// Adds a draft invoice, or changes the invoice draft with the id, and answers its id; sent again with its key, it adds one.
    pub async fn invoice(
        &self,
        org: OrgId,
        id: Option<DocumentId>,
        sale: Sale,
        key: Option<IdempotencyKey>,
    ) -> Result<DocumentId, Error> {
        self.draft(org, SaleKind::Invoice, id, None, sale, key).await
    }

    /// Adds a draft credit note, against the approved invoice `reference` or none, or changes the credit note draft with the id.
    pub async fn credit_note(
        &self,
        org: OrgId,
        id: Option<DocumentId>,
        reference: Option<DocumentId>,
        sale: Sale,
        key: Option<IdempotencyKey>,
    ) -> Result<DocumentId, Error> {
        self.draft(org, SaleKind::CreditNote, id, reference, sale, key).await
    }

    /// Adds a draft debit note, against the approved invoice `reference` or none, or changes the debit note draft with the id.
    pub async fn debit_note(
        &self,
        org: OrgId,
        id: Option<DocumentId>,
        reference: Option<DocumentId>,
        sale: Sale,
        key: Option<IdempotencyKey>,
    ) -> Result<DocumentId, Error> {
        self.draft(org, SaleKind::DebitNote, id, reference, sale, key).await
    }

    /// The sales document with the id.
    pub async fn document(&self, org: OrgId, id: DocumentId) -> Result<SaleDocument, Error> {
        self.0
            .read(org, DOCUMENT, move |db| {
                Box::pin(async move { found(db, org, id).await })
            })
            .await
    }

    /// The exact entry approving the draft would post now, every leg and the pack's tax lines; it writes nothing.
    pub async fn preview(&self, org: OrgId, id: DocumentId) -> Result<Preview, Error> {
        let packs = Arc::clone(&self.0.packs);
        self.0
            .read(org, PREVIEW, move |db| {
                Box::pin(async move {
                    let pack = pack_of(&packs, db, org).await?;
                    let found = draft(db, org, id).await?;
                    let (checked, tax) = reckon(db, org, pack.tax(), &found).await?;
                    Ok(Preview::of(&checked, tax))
                })
            })
            .await
    }

    /// Approves the draft in one transaction: its number from its kind's series, its party frozen, its entry posted under that number, which it answers.
    pub async fn approve(&self, org: OrgId, id: DocumentId) -> Result<String, Error> {
        let packs = Arc::clone(&self.0.packs);
        let record = sales::sale_record(id);
        self.0
            .write(org, APPROVE, record, id.get().to_string(), None, move |db| {
                Box::pin(async move {
                    let pack = pack_of(&packs, db, org).await?;
                    approve(db, org, pack.tax(), id).await
                })
            })
            .await
    }

    /// Voids the approved document by a reversal of its entry dated `on`, whose number it answers; an invoice with approved notes against it stays.
    pub async fn void(&self, org: OrgId, id: DocumentId, on: Date) -> Result<String, Error> {
        let record = sales::sale_record(id);
        let detail = format!("{} on {on}", id.get());
        self.0
            .write(org, VOID, record, detail, None, move |db| {
                Box::pin(async move { void(db, org, id, on).await })
            })
            .await
    }

    /// Discards the draft; it took no number.
    pub async fn discard(&self, org: OrgId, id: DocumentId) -> Result<(), Error> {
        let record = sales::sale_record(id);
        self.0
            .write(org, DISCARD, record, id.get().to_string(), None, move |db| {
                Box::pin(async move {
                    draft(db, org, id).await?;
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
    let number = match DocumentCall::of(&ask, APPROVE, VOID)? {
        DocumentCall::Approve(id) => approve(ask.db, ask.org, ask.tax, id).await?,
        DocumentCall::Void(id, on) => void(ask.db, ask.org, id, on).await?,
    };
    Ok(Reply::One(text(&number)))
}
