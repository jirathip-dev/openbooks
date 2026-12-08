use openbooks_core::{Date, OrgId, Scalar, Schema, Shape};
use sqlx::{PgConnection, query, query_as, query_scalar};

use crate::audit::Record;
use crate::entries::{field, line_value};

const YEAR_STATE: &str = "SELECT (to_jsonb(y) - 'org_id')::text FROM ledger.year y WHERE org_id = $1 AND year = $2";

/// A year's close by the year, as the audit log files it.
pub fn year_record(year: i16) -> Record {
    Record::new(format!("year:{year}"), YEAR_STATE).whole(year)
}

/// A year that was closed once: whether it is closed now, the reason it was last reopened for, and how often it was reopened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiscalYear {
    pub year: u16,
    pub closed: bool,
    pub reason: Option<String>,
    pub reopened: u32,
}

/// What an income or expense account holds at a day, by the dimension values its lines carry, in base currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearResult {
    pub account: String,
    pub dimensions: [Option<String>; 3],
    pub base: i64,
}

/// Whether the year the day is in is closed.
pub async fn closed(db: &mut PgConnection, org: OrgId, day: Date) -> Result<bool, sqlx::Error> {
    query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ledger.year WHERE org_id = $1 AND closed \
         AND year = extract(year FROM $2::date))",
    )
    .bind(org.get())
    .bind(day.to_string())
    .fetch_one(db)
    .await
}

/// Up to `limit` years ever closed, by year, from just after `after`, written YYYY.
pub async fn years(
    db: &mut PgConnection,
    org: OrgId,
    after: Option<&str>,
    limit: i64,
) -> Result<Vec<FiscalYear>, sqlx::Error> {
    let rows: Vec<(i16, bool, Option<String>, i32)> = query_as(
        "SELECT year, closed, reason, reopened FROM ledger.year \
         WHERE org_id = $1 AND ($2::text IS NULL OR lpad(year::text, 4, '0') > $2) ORDER BY year LIMIT $3",
    )
    .bind(org.get())
    .bind(after)
    .bind(limit)
    .fetch_all(db)
    .await?;
    let years = rows.into_iter().map(|(year, closed, reason, reopened)| FiscalYear {
        year: u16::try_from(year).unwrap_or_default(),
        closed,
        reason,
        reopened: u32::try_from(reopened).unwrap_or_default(),
    });
    Ok(years.collect())
}

/// Whether the books hold a posted entry dated before the day.
pub async fn posted_before(db: &mut PgConnection, org: OrgId, day: Date) -> Result<bool, sqlx::Error> {
    query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ledger.entry WHERE org_id = $1 AND posted_at IS NOT NULL AND entry_date < $2::date)",
    )
    .bind(org.get())
    .bind(day.to_string())
    .fetch_one(db)
    .await
}

type ResultRow = (String, Option<String>, Option<String>, Option<String>, i64);

/// Each income and expense account's balance at the day by the dimension values its lines carry, leaving out those at zero.
pub async fn results(db: &mut PgConnection, org: OrgId, day: Date) -> Result<Vec<YearResult>, sqlx::Error> {
    let sql = format!(
        "SELECT code, one, two, three, sum(base)::bigint FROM (SELECT a.code, {} AS one, {} AS two, {} AS three, \
         l.base_minor AS base FROM ledger.line l JOIN ledger.entry e ON e.org_id = l.org_id AND e.entry_id = l.entry_id \
         JOIN ledger.account a ON a.org_id = l.org_id AND a.account_id = l.account_id \
         WHERE l.org_id = $1 AND e.posted_at IS NOT NULL AND e.entry_date <= $2::date AND a.type IN ('income', 'expense')) t \
         GROUP BY code, one, two, three HAVING sum(base) <> 0 ORDER BY code, one, two, three",
        line_value(1),
        line_value(2),
        line_value(3)
    );
    let rows: Vec<ResultRow> = query_as(&sql)
        .bind(org.get())
        .bind(day.to_string())
        .fetch_all(db)
        .await?;
    let results = rows.into_iter().map(|(account, one, two, three, base)| YearResult {
        account,
        dimensions: [one, two, three],
        base,
    });
    Ok(results.collect())
}

/// The number of the entry that closes the year and is not reversed, if there is one.
pub async fn closing_entry(db: &mut PgConnection, org: OrgId, year: i16) -> Result<Option<String>, sqlx::Error> {
    query_scalar(
        "SELECT e.number FROM ledger.entry e WHERE e.org_id = $1 AND e.closes = $2 AND e.reverses IS NULL \
         AND NOT EXISTS (SELECT 1 FROM ledger.entry r WHERE r.org_id = e.org_id AND r.reverses = e.entry_id)",
    )
    .bind(org.get())
    .bind(year)
    .fetch_optional(db)
    .await
}

/// Whether the entry with the number closes a year or reopens one.
pub async fn closes(db: &mut PgConnection, org: OrgId, number: &str) -> Result<bool, sqlx::Error> {
    query_scalar("SELECT EXISTS (SELECT 1 FROM ledger.entry WHERE org_id = $1 AND number = $2 AND closes IS NOT NULL)")
        .bind(org.get())
        .bind(number)
        .fetch_one(db)
        .await
}

/// Marks the year closed.
pub async fn close(db: &mut PgConnection, org: OrgId, year: i16) -> Result<(), sqlx::Error> {
    query(
        "INSERT INTO ledger.year (org_id, year, closed) VALUES ($1, $2, true) \
         ON CONFLICT (org_id, year) DO UPDATE SET closed = true",
    )
    .bind(org.get())
    .bind(year)
    .execute(db)
    .await
    .map(drop)
}

/// Marks the closed year open for the reason, counting the reopening.
pub async fn reopen(db: &mut PgConnection, org: OrgId, year: i16, reason: &str) -> Result<(), sqlx::Error> {
    query("UPDATE ledger.year SET closed = false, reason = $3, reopened = reopened + 1 WHERE org_id = $1 AND year = $2")
        .bind(org.get())
        .bind(year)
        .bind(reason)
        .execute(db)
        .await
        .map(drop)
}

impl Shape for FiscalYear {
    fn schema() -> Schema {
        Schema::Object(vec![
            field("year", "The year, January to December.", u16::schema()),
            field("closed", "Whether it is closed.", bool::schema()),
            field(
                "reason",
                "The reason it was last reopened for; absent if it never was.",
                Option::<String>::schema(),
            ),
            field(
                "reopened",
                "How often it was reopened.",
                Schema::Scalar(Scalar::integer("int32", 0)),
            ),
        ])
    }
}
