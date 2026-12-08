use openbooks_core::{Date, DocumentId, DocumentState, OrgId, Page, SaleKind, Schema, Shape};
use sqlx::{PgConnection, query, query_as, query_scalar};

use crate::audit::Record;
use crate::entries::{day_of, field};
use crate::schema::refused;

const SALE_STATE: &str = "SELECT jsonb_build_object('family', d.family, 'kind', d.kind, 'state', d.state, \
     'number', d.number, 'book', d.book, 'date', d.document_date, 'memo', d.memo, 'contact', d.contact, \
     'reference', d.reference_id, 'party', jsonb_build_object('name', d.party_name, 'tax_id', d.party_tax_id), \
     'lines', (SELECT jsonb_agg(jsonb_build_object('account', l.account, 'amount', l.amount_minor, \
     'codes', to_jsonb(l.tax_codes), 'dimensions', jsonb_build_array(l.slot1, l.slot2, l.slot3)) ORDER BY l.line_no) \
     FROM ledger.document_line l WHERE l.org_id = d.org_id AND l.document_id = d.document_id \
     AND l.revision = d.revision))::text FROM ledger.document d WHERE d.org_id = $1 AND d.document_id = $2::bigint";

/// A sales document by its id, with its current lines, as the audit log files it.
pub fn sale_record(id: DocumentId) -> Record {
    let id = id.get().to_string();
    Record::new(format!("document:{id}"), SALE_STATE).text(&id)
}

/// One line of a sales document: the income account, its amount before tax in minor units of the base currency, the pack's tax codes it carries and its dimension values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleLine {
    pub account: String,
    pub amount: i64,
    pub codes: Vec<String>,
    pub dimensions: [Option<String>; 3],
}

/// What a sales document says: its day, memo, the customer it is to and its lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sale {
    pub date: Date,
    pub memo: String,
    pub contact: String,
    pub lines: Vec<SaleLine>,
}

/// A sales document: its id and kind, its state, the number approval gave it, its party as approval froze it, the invoice a note refers to, and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleDocument {
    pub id: DocumentId,
    pub kind: SaleKind,
    pub state: DocumentState,
    pub number: Option<String>,
    pub party: Option<String>,
    pub reference: Option<DocumentId>,
    pub sale: Sale,
}

/// Adds a draft sales document of the kind under the id.
pub async fn add(
    db: &mut PgConnection,
    org: OrgId,
    kind: SaleKind,
    id: DocumentId,
    reference: Option<DocumentId>,
    sale: &Sale,
) -> Result<(), sqlx::Error> {
    query(
        "INSERT INTO ledger.document (org_id, document_id, family, kind, book, document_date, memo, contact, reference_id) \
         VALUES ($1, $2, 'trade', $3, 'sales', $4::date, $5, $6, $7)",
    )
    .bind(org.get())
    .bind(id.get())
    .bind(kind.as_str())
    .bind(sale.date.to_string())
    .bind(&sale.memo)
    .bind(&sale.contact)
    .bind(reference.map(DocumentId::get))
    .execute(&mut *db)
    .await?;
    add_lines(db, org, id, 1, &sale.lines).await
}

/// Changes a draft sales document: its lines go in as a new revision, so none is ever removed.
pub async fn change(
    db: &mut PgConnection,
    org: OrgId,
    id: DocumentId,
    reference: Option<DocumentId>,
    sale: &Sale,
) -> Result<(), sqlx::Error> {
    let revision: i32 = query_scalar(
        "UPDATE ledger.document SET document_date = $3::date, memo = $4, contact = $5, reference_id = $6, \
         revision = revision + 1 WHERE org_id = $1 AND document_id = $2 RETURNING revision",
    )
    .bind(org.get())
    .bind(id.get())
    .bind(sale.date.to_string())
    .bind(&sale.memo)
    .bind(&sale.contact)
    .bind(reference.map(DocumentId::get))
    .fetch_one(&mut *db)
    .await?;
    add_lines(db, org, id, revision, &sale.lines).await
}

async fn add_lines(
    db: &mut PgConnection,
    org: OrgId,
    id: DocumentId,
    revision: i32,
    lines: &[SaleLine],
) -> Result<(), sqlx::Error> {
    for (n, line) in (1_i32..).zip(lines) {
        let [one, two, three] = &line.dimensions;
        query(
            "INSERT INTO ledger.document_line (org_id, document_id, revision, line_no, account, currency, amount_minor, \
             base_minor, slot1, slot2, slot3, tax_codes) SELECT $1, $2, $3, $4, $5, base_currency, $6, $6, $7, $8, $9, $10 \
             FROM ledger.org WHERE org_id = $1",
        )
        .bind(org.get())
        .bind(id.get())
        .bind(revision)
        .bind(n)
        .bind(&line.account)
        .bind(line.amount)
        .bind(one)
        .bind(two)
        .bind(three)
        .bind(&line.codes)
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

type Row = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    i32,
    i32,
    i32,
    String,
    Option<String>,
);

type LineRow = (String, i64, Vec<String>, Option<String>, Option<String>, Option<String>);

/// The sales document with the id, with its current lines; none for a document of another kind.
pub async fn sale(db: &mut PgConnection, org: OrgId, id: DocumentId) -> Result<Option<SaleDocument>, sqlx::Error> {
    let row: Option<Row> = query_as(
        "SELECT kind, state, number, party_name, reference_id, extract(year FROM document_date)::int, \
         extract(month FROM document_date)::int, extract(day FROM document_date)::int, memo, contact \
         FROM ledger.document WHERE org_id = $1 AND document_id = $2 AND kind <> 'journal'",
    )
    .bind(org.get())
    .bind(id.get())
    .fetch_optional(&mut *db)
    .await?;
    let Some((kind, state, number, party, reference, year, month, day, memo, contact)) = row else {
        return Ok(None);
    };
    let lines: Vec<LineRow> = query_as(
        "SELECT l.account, l.amount_minor, l.tax_codes, l.slot1, l.slot2, l.slot3 \
         FROM ledger.document_line l JOIN ledger.document d USING (org_id, document_id, revision) \
         WHERE l.org_id = $1 AND l.document_id = $2 ORDER BY l.line_no",
    )
    .bind(org.get())
    .bind(id.get())
    .fetch_all(db)
    .await?;
    let lines = lines
        .into_iter()
        .map(|(account, amount, codes, one, two, three)| SaleLine {
            account,
            amount,
            codes,
            dimensions: [one, two, three],
        });
    let sale = Sale {
        date: day_of(year, month, day)?,
        memo,
        contact: contact.unwrap_or_default(),
        lines: lines.collect(),
    };
    Ok(Some(SaleDocument {
        id,
        kind: SaleKind::parse(&kind).map_err(refused)?,
        state: DocumentState::parse(&state).map_err(refused)?,
        number,
        party,
        reference: reference.map(DocumentId::new).transpose().map_err(refused)?,
        sale,
    }))
}

/// What is still open on an approved invoice: what it and the approved notes that refer to it posted to its customer's account.
pub async fn open_on(db: &mut PgConnection, org: OrgId, invoice: DocumentId) -> Result<i64, sqlx::Error> {
    query_scalar(
        "SELECT coalesce(sum(l.base_minor), 0)::bigint FROM ledger.document d \
         JOIN ledger.line l ON l.org_id = d.org_id AND l.entry_id = d.entry_id AND l.contact_id IS NOT NULL \
         WHERE d.org_id = $1 AND d.state = 'approved' AND (d.document_id = $2 OR d.reference_id = $2)",
    )
    .bind(org.get())
    .bind(invoice.get())
    .fetch_one(db)
    .await
}

/// Whether an approved note refers to the document.
pub async fn noted(db: &mut PgConnection, org: OrgId, id: DocumentId) -> Result<bool, sqlx::Error> {
    query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ledger.document WHERE org_id = $1 AND reference_id = $2 AND state = 'approved')",
    )
    .bind(org.get())
    .bind(id.get())
    .fetch_one(db)
    .await
}

impl Shape for SaleLine {
    fn schema() -> Schema {
        Schema::Object(vec![
            field("account", "The income account's code.", String::schema()),
            field(
                "amount",
                "Its amount before tax, above zero, in minor units of the base currency.",
                i64::schema(),
            ),
            field(
                "codes",
                "The codes of the company's pack's taxes it carries.",
                Page::<String>::schema(),
            ),
            field(
                "slot1",
                "The code of the line's value of the kind in slot 1, Project.",
                Option::<String>::schema(),
            ),
            field(
                "slot2",
                "The code of the line's value of the kind in slot 2.",
                Option::<String>::schema(),
            ),
            field(
                "slot3",
                "The code of the line's value of the kind in slot 3.",
                Option::<String>::schema(),
            ),
        ])
    }
}

impl Shape for Sale {
    fn schema() -> Schema {
        Schema::Object(vec![
            field("date", "The day it is dated.", Date::schema()),
            field("memo", "What it is for.", String::schema()),
            field(
                "contact",
                "The code of the customer it is to, frozen as its party on approval.",
                String::schema(),
            ),
            field(
                "lines",
                "Its lines, in order, as one page with no next.",
                Page::<SaleLine>::schema(),
            ),
        ])
    }
}

impl Shape for SaleDocument {
    fn schema() -> Schema {
        let maybe = Option::<String>::schema;
        Schema::Object(vec![
            field("id", "The document's id.", DocumentId::schema()),
            field("kind", "What it does to what its customer owes.", SaleKind::schema()),
            field("state", "Where it is in its life.", DocumentState::schema()),
            field(
                "number",
                "The number approval gave it and its entry; a void one keeps it.",
                maybe(),
            ),
            field("party", "Its party's name, frozen on approval.", maybe()),
            field(
                "reference",
                "The invoice a note refers to; absent on an invoice and a note that refers to none.",
                Option::<DocumentId>::schema(),
            ),
            field("sale", "What it says.", Sale::schema()),
        ])
    }
}
