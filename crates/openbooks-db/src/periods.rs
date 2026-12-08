use openbooks_core::{Date, Field, Month, OrgId, Scalar, Schema, Shape};
use sqlx::{PgConnection, query, query_as, query_scalar};

use crate::audit::Record;
use crate::schema::refused;

const PERIOD_STATE: &str =
    "SELECT (to_jsonb(p) - 'org_id')::text FROM ledger.period p WHERE org_id = $1 AND month = $2::date";

fn first_day(month: Month) -> String {
    format!("{month}-01")
}

/// A month's lock by the month, as the audit log files it.
pub fn period_record(month: Month) -> Record {
    Record::new(format!("period:{month}"), PERIOD_STATE).text(&first_day(month))
}

/// A month that was locked once: whether it is locked now, the reason given last, and how often it was reopened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthLock {
    pub month: Month,
    pub locked: bool,
    pub reason: String,
    pub reopened: u32,
}

/// Whether the month the day is in is locked.
pub async fn locked(db: &mut PgConnection, org: OrgId, day: Date) -> Result<bool, sqlx::Error> {
    query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ledger.period WHERE org_id = $1 AND locked \
         AND month = date_trunc('month', $2::date)::date)",
    )
    .bind(org.get())
    .bind(day.to_string())
    .fetch_one(db)
    .await
}

/// Up to `limit` months ever locked, by month, from just after `after`, written YYYY-MM.
pub async fn months(
    db: &mut PgConnection,
    org: OrgId,
    after: Option<&str>,
    limit: i64,
) -> Result<Vec<MonthLock>, sqlx::Error> {
    let rows: Vec<(i32, i32, bool, String, i32)> = query_as(
        "SELECT extract(year FROM month)::int, extract(month FROM month)::int, locked, reason, reopened \
         FROM ledger.period WHERE org_id = $1 AND ($2::text IS NULL OR to_char(month, 'YYYY-MM') > $2) \
         ORDER BY month LIMIT $3",
    )
    .bind(org.get())
    .bind(after)
    .bind(limit)
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|(year, month, locked, reason, reopened)| {
            let year = u16::try_from(year).unwrap_or_default();
            let month = u8::try_from(month).unwrap_or_default();
            Ok(MonthLock {
                month: Month::new(year, month).map_err(refused)?,
                locked,
                reason,
                reopened: u32::try_from(reopened).unwrap_or_default(),
            })
        })
        .collect()
}

/// Locks the month for the reason.
pub async fn lock(db: &mut PgConnection, org: OrgId, month: Month, reason: &str) -> Result<(), sqlx::Error> {
    query(
        "INSERT INTO ledger.period (org_id, month, locked, reason) VALUES ($1, $2::date, true, $3) \
         ON CONFLICT (org_id, month) DO UPDATE SET locked = true, reason = excluded.reason",
    )
    .bind(org.get())
    .bind(first_day(month))
    .bind(reason)
    .execute(db)
    .await
    .map(drop)
}

/// Locks every month of the year not locked yet for the reason, keeping the reason of those locked already.
pub async fn lock_year(db: &mut PgConnection, org: OrgId, year: i16, reason: &str) -> Result<(), sqlx::Error> {
    query(
        "INSERT INTO ledger.period (org_id, month, locked, reason) \
         SELECT $1, make_date($2, m, 1), true, $3 FROM generate_series(1, 12) m \
         ON CONFLICT (org_id, month) DO UPDATE SET locked = true, reason = excluded.reason WHERE NOT ledger.period.locked",
    )
    .bind(org.get())
    .bind(i32::from(year))
    .bind(reason)
    .execute(db)
    .await
    .map(drop)
}

/// Reopens the locked month for the reason, counting the reopening.
pub async fn reopen(db: &mut PgConnection, org: OrgId, month: Month, reason: &str) -> Result<(), sqlx::Error> {
    query(
        "UPDATE ledger.period SET locked = false, reason = $3, reopened = reopened + 1 \
         WHERE org_id = $1 AND month = $2::date",
    )
    .bind(org.get())
    .bind(first_day(month))
    .bind(reason)
    .execute(db)
    .await
    .map(drop)
}

fn field(name: &'static str, about: &'static str, schema: Schema) -> Field {
    Field { name, about, schema }
}

impl Shape for MonthLock {
    fn schema() -> Schema {
        Schema::Object(vec![
            field("month", "The month, written YYYY-MM.", Month::schema()),
            field("locked", "Whether postings dated in it are refused.", bool::schema()),
            field(
                "reason",
                "The reason given when it was last locked or reopened.",
                String::schema(),
            ),
            field(
                "reopened",
                "How often it was reopened.",
                Schema::Scalar(Scalar::integer("int32", 0)),
            ),
        ])
    }
}
