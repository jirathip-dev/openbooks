use openbooks_core::{BookKind, Date, Field, OrgId, Origin, Period, Refusal, Scalar, Schema, Shape};
use sqlx::{PgConnection, query, query_as, query_scalar};

use crate::audit::Record;
use crate::schema::refused;

macro_rules! entry_state {
    ($where:literal) => {
        concat!(
            "SELECT jsonb_build_object('number', e.number, 'book', e.book, 'date', e.entry_date, 'memo', e.memo, \
             'origin', e.origin, 'series', (SELECT n.code FROM ledger.number n WHERE n.org_id = e.org_id AND n.number = e.number), \
             'reverses', (SELECT r.number FROM ledger.entry r WHERE r.org_id = e.org_id AND r.entry_id = e.reverses), \
             'lines', (SELECT jsonb_agg(jsonb_build_object('account', a.code, 'contact', (SELECT c.code FROM ledger.contact c \
             WHERE c.org_id = l.org_id AND c.contact_id = l.contact_id), 'currency', l.currency, 'amount', l.amount_minor, 'base', l.base_minor, 'dimensions', (SELECT jsonb_object_agg(k.slot, v.code) \
             FROM ledger.line_dimension d JOIN ledger.dimension k ON k.org_id = d.org_id AND k.kind_id = d.kind_id \
             JOIN ledger.dimension_value v ON v.org_id = d.org_id AND v.value_id = d.value_id \
             WHERE d.org_id = l.org_id AND d.entry_id = l.entry_id AND d.line_no = l.line_no)) ORDER BY l.line_no) \
             FROM ledger.line l JOIN ledger.account a ON a.org_id = l.org_id AND a.account_id = l.account_id \
             WHERE l.org_id = e.org_id AND l.entry_id = e.entry_id))::text FROM ledger.entry e WHERE e.org_id = $1 AND ",
            $where
        )
    };
}

/// The entry from an origin, with its lines, as the audit log files it.
pub fn entry_record(origin: &Origin) -> Record {
    let state = entry_state!("e.origin = $2");
    Record::new(format!("entry:{}", origin.as_str()), state).text(origin.as_str())
}

/// The entry that reverses the one with the number, with its lines, as the audit log files it.
pub fn reversal_record(number: &str) -> Record {
    let state = entry_state!("e.reverses = (SELECT entry_id FROM ledger.entry WHERE org_id = $1 AND number = $2)");
    Record::new(format!("reversal:{number}"), state).text(number)
}

/// One line of an entry: the account, the contact it is with, the amount in its currency, its value in the base currency, and the value code it carries in each of the three dimension slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub account: String,
    pub contact: Option<String>,
    pub currency: String,
    pub amount: i64,
    pub base: i64,
    pub dimensions: [Option<String>; 3],
}

/// What a host or pack hands the books to post: the one book, the day, a memo and the lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posting {
    pub book: BookKind,
    pub date: Date,
    pub memo: String,
    pub lines: Vec<Line>,
}

/// A posted entry: its number and the series that gave it, its book, day and memo, where it came from, what it reverses or is reversed by, and whether it was imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub number: String,
    pub series: String,
    pub book: BookKind,
    pub date: Date,
    pub memo: String,
    pub origin: Option<String>,
    pub reverses: Option<String>,
    pub reversed_by: Option<String>,
    pub imported: bool,
}

/// A posted entry with its lines in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostedEntry {
    pub entry: Entry,
    pub lines: Vec<Line>,
}

const ENTRY: &str = "SELECT e.number, n.code, e.book, extract(year FROM e.entry_date)::int, extract(month FROM e.entry_date)::int, \
     extract(day FROM e.entry_date)::int, e.memo, e.origin, r.number, b.number, s.imported FROM ledger.entry e \
     JOIN ledger.number n ON n.org_id = e.org_id AND n.number = e.number \
     JOIN ledger.series s ON s.org_id = n.org_id AND s.code = n.code \
     LEFT JOIN ledger.entry r ON r.org_id = e.org_id AND r.entry_id = e.reverses \
     LEFT JOIN ledger.entry b ON b.org_id = e.org_id AND b.reverses = e.entry_id";

type EntryRow = (
    String,
    String,
    String,
    i32,
    i32,
    i32,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    bool,
);

fn entry(
    (number, series, book, year, month, day, memo, origin, reverses, reversed_by, imported): EntryRow,
) -> Result<Entry, sqlx::Error> {
    Ok(Entry {
        number,
        series,
        book: BookKind::parse(&book).map_err(refused)?,
        date: day_of(year, month, day)?,
        memo,
        origin,
        reverses,
        reversed_by,
        imported,
    })
}

pub(crate) fn day_of(year: i32, month: i32, day: i32) -> Result<Date, sqlx::Error> {
    let part = |n: i32| u8::try_from(n).unwrap_or_default();
    let year = u16::try_from(year).unwrap_or_default();
    Date::new(year, part(month), part(day)).map_err(refused)
}

/// The posted entry with the number, if there is one.
pub async fn entry_by_number(db: &mut PgConnection, org: OrgId, number: &str) -> Result<Option<Entry>, sqlx::Error> {
    let sql = format!("{ENTRY} WHERE e.org_id = $1 AND e.number = $2 AND e.posted_at IS NOT NULL");
    let row = query_as(&sql).bind(org.get()).bind(number).fetch_optional(db).await?;
    row.map(entry).transpose()
}

pub(crate) fn bounds(period: Period) -> (Option<String>, Option<String>) {
    let text = |d: Option<Date>| d.map(|d| d.to_string());
    (text(period.from()), text(period.to()))
}

/// Up to `limit` of a book's posted entries dated in the period, by series and then number, from just after the entry numbered `after`.
pub async fn entries(
    db: &mut PgConnection,
    org: OrgId,
    book: BookKind,
    period: Period,
    after: Option<&str>,
    limit: i64,
) -> Result<Vec<Entry>, sqlx::Error> {
    let sql = format!(
        "{ENTRY} WHERE e.org_id = $1 AND e.book = $2 AND e.posted_at IS NOT NULL \
         AND ($3::date IS NULL OR e.entry_date >= $3::date) AND ($4::date IS NULL OR e.entry_date <= $4::date) \
         AND ($5::text IS NULL OR (n.code, e.number) > ((SELECT c.code FROM ledger.number c WHERE c.org_id = $1 AND c.number = $5), $5)) \
         ORDER BY n.code, e.number LIMIT $6"
    );
    let (from, to) = bounds(period);
    let rows: Vec<EntryRow> = query_as(&sql)
        .bind(org.get())
        .bind(book.as_str())
        .bind(from)
        .bind(to)
        .bind(after)
        .bind(limit)
        .fetch_all(db)
        .await?;
    rows.into_iter().map(entry).collect()
}

pub(crate) fn line_value(slot: u8) -> String {
    format!(
        "(SELECT v.code FROM ledger.line_dimension d JOIN ledger.dimension k ON k.org_id = d.org_id AND k.kind_id = d.kind_id \
         JOIN ledger.dimension_value v ON v.org_id = d.org_id AND v.value_id = d.value_id \
         WHERE d.org_id = l.org_id AND d.entry_id = l.entry_id AND d.line_no = l.line_no AND k.slot = {slot})"
    )
}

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

/// The lines of the entry with the number, in order.
pub async fn lines(db: &mut PgConnection, org: OrgId, number: &str) -> Result<Vec<Line>, sqlx::Error> {
    let sql = format!(
        "SELECT a.code, c.code, l.currency, l.amount_minor, l.base_minor, {}, {}, {} FROM ledger.line l \
         JOIN ledger.account a ON a.org_id = l.org_id AND a.account_id = l.account_id \
         LEFT JOIN ledger.contact c ON c.org_id = l.org_id AND c.contact_id = l.contact_id \
         JOIN ledger.entry e ON e.org_id = l.org_id AND e.entry_id = l.entry_id \
         WHERE l.org_id = $1 AND e.number = $2 ORDER BY l.line_no",
        line_value(1),
        line_value(2),
        line_value(3)
    );
    let rows: Vec<LineRow> = query_as(&sql).bind(org.get()).bind(number).fetch_all(db).await?;
    let lines = rows
        .into_iter()
        .map(|(account, contact, currency, amount, base, one, two, three)| Line {
            account,
            contact,
            currency,
            amount,
            base,
            dimensions: [one, two, three],
        });
    Ok(lines.collect())
}

/// The lines with each amount and base value turned to its negative, as a reversal posts them.
pub fn negated(mut lines: Vec<Line>) -> Result<Vec<Line>, Refusal> {
    for line in &mut lines {
        line.amount = line.amount.checked_neg().ok_or(Refusal::OVERFLOW)?;
        line.base = line.base.checked_neg().ok_or(Refusal::OVERFLOW)?;
    }
    Ok(lines)
}

/// Whether an entry from the origin is in the books.
pub async fn origin_taken(db: &mut PgConnection, org: OrgId, origin: &Origin) -> Result<bool, sqlx::Error> {
    query_scalar("SELECT EXISTS (SELECT 1 FROM ledger.entry WHERE org_id = $1 AND origin = $2)")
        .bind(org.get())
        .bind(origin.as_str())
        .fetch_one(db)
        .await
}

/// Whether the entry from the origin was imported with this content: none if there is no entry from it.
pub async fn imported_as(
    db: &mut PgConnection,
    org: OrgId,
    origin: &Origin,
    content: &str,
) -> Result<Option<bool>, sqlx::Error> {
    query_scalar(
        "SELECT coalesce(hash = encode(sha256(convert_to($3, 'UTF8')), 'hex'), false) FROM ledger.entry \
         WHERE org_id = $1 AND origin = $2",
    )
    .bind(org.get())
    .bind(origin.as_str())
    .bind(content)
    .fetch_optional(db)
    .await
}

/// Where a posted entry comes from: the host's or pack's origin, the content an import is hashed by, the entry it reverses, and the year it closes or reopens.
#[derive(Debug, Clone, Copy, Default)]
pub struct Source<'a> {
    pub origin: Option<&'a Origin>,
    pub content: Option<&'a str>,
    pub reverses: Option<&'a str>,
    pub closes: Option<i16>,
}

/// Posts the entry under a number a series gave already; the balance and the required dimensions are checked again as the transaction commits.
pub async fn post(
    db: &mut PgConnection,
    org: OrgId,
    posting: &Posting,
    number: &str,
    from: Source<'_>,
) -> Result<(), sqlx::Error> {
    let entry: i64 = query_scalar(
        "INSERT INTO ledger.entry (org_id, book, entry_date, memo, number, origin, hash, reverses, closes) \
         VALUES ($1, $2, $3::date, $4, $5, $6, encode(sha256(convert_to($7, 'UTF8')), 'hex'), \
         (SELECT entry_id FROM ledger.entry WHERE org_id = $1 AND number = $8), $9) RETURNING entry_id",
    )
    .bind(org.get())
    .bind(posting.book.as_str())
    .bind(posting.date.to_string())
    .bind(&posting.memo)
    .bind(number)
    .bind(from.origin.map(Origin::as_str))
    .bind(from.content)
    .bind(from.reverses)
    .bind(from.closes)
    .fetch_one(&mut *db)
    .await?;
    for (n, line) in (1_i32..).zip(&posting.lines) {
        add_line(db, org, entry, n, line).await?;
    }
    query("UPDATE ledger.entry SET posted_at = now() WHERE org_id = $1 AND entry_id = $2")
        .bind(org.get())
        .bind(entry)
        .execute(db)
        .await
        .map(drop)
}

async fn add_line(db: &mut PgConnection, org: OrgId, entry: i64, n: i32, line: &Line) -> Result<(), sqlx::Error> {
    query(
        "INSERT INTO ledger.line (org_id, entry_id, line_no, account_id, currency, amount_minor, base_minor, contact_id) \
         SELECT $1, $2, $3, account_id, $4, $5, $6, (SELECT contact_id FROM ledger.contact WHERE org_id = $1 AND code = $8) \
         FROM ledger.account WHERE org_id = $1 AND code = $7",
    )
    .bind(org.get())
    .bind(entry)
    .bind(n)
    .bind(&line.currency)
    .bind(line.amount)
    .bind(line.base)
    .bind(&line.account)
    .bind(&line.contact)
    .execute(&mut *db)
    .await?;
    for (slot, value) in (1_i16..).zip(&line.dimensions) {
        let Some(value) = value else { continue };
        query(
            "INSERT INTO ledger.line_dimension (org_id, entry_id, line_no, kind_id, value_id) \
             SELECT v.org_id, $2, $3, v.kind_id, v.value_id FROM ledger.dimension_value v \
             JOIN ledger.dimension k ON k.org_id = v.org_id AND k.kind_id = v.kind_id \
             WHERE v.org_id = $1 AND k.slot = $4 AND NOT k.removed AND v.code = $5",
        )
        .bind(org.get())
        .bind(entry)
        .bind(n)
        .bind(slot)
        .bind(value)
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

pub(crate) fn field(name: &'static str, about: &'static str, schema: Schema) -> Field {
    Field { name, about, schema }
}

pub(crate) fn minor() -> Schema {
    Schema::Scalar(Scalar {
        minimum: None,
        ..Scalar::integer("int64", 0)
    })
}

impl Shape for Line {
    fn schema() -> Schema {
        let value = Option::<String>::schema;
        Schema::Object(vec![
            field("account", "The account's code.", String::schema()),
            field(
                "contact",
                "The code of the customer, supplier or employee the line is with.",
                value(),
            ),
            field(
                "currency",
                "The code of the currency the amount is in.",
                String::schema(),
            ),
            field(
                "amount",
                "The amount in minor units, a debit above zero and a credit below.",
                minor(),
            ),
            field(
                "base",
                "Its value in minor units of the base currency, signed like the amount.",
                minor(),
            ),
            field(
                "slot1",
                "The code of the line's value of the kind in slot 1, Project.",
                value(),
            ),
            field("slot2", "The code of the line's value of the kind in slot 2.", value()),
            field("slot3", "The code of the line's value of the kind in slot 3.", value()),
        ])
    }
}

impl Shape for Entry {
    fn schema() -> Schema {
        let maybe = Option::<String>::schema;
        Schema::Object(vec![
            field("number", "The entry's number, unique in the company.", String::schema()),
            field(
                "series",
                "The code of the number series that gave its number.",
                String::schema(),
            ),
            field("book", "The one book it is in.", BookKind::schema()),
            field("date", "The day it is dated.", Date::schema()),
            field("memo", "What it is for.", String::schema()),
            field(
                "origin",
                "The host's or pack's reference for it; absent for a reversal.",
                maybe(),
            ),
            field("reverses", "The number of the entry it reverses.", maybe()),
            field("reversed_by", "The number of the entry that reverses it.", maybe()),
            field(
                "imported",
                "Whether it was imported with a number from before.",
                bool::schema(),
            ),
        ])
    }
}

impl Shape for PostedEntry {
    fn schema() -> Schema {
        Schema::Object(vec![
            field("entry", "The entry.", Entry::schema()),
            field(
                "lines",
                "Its lines, in order, on one page.",
                <openbooks_core::Page<Line>>::schema(),
            ),
        ])
    }
}
