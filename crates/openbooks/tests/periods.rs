use openbooks::testing::TestHost;
use openbooks::{Error, Imported, Line, MonthLock, Openbooks, Posting, Rule};
use openbooks_core::{BookKind, Date, Month, OrgId, Origin, Refusal};
use serde_json::{Value, json};
use sqlx::{PgPool, query_scalar, raw_sql};

use super::common;

use common::{Res, books, broke, chart, ties};

type Books = Openbooks<TestHost>;

async fn opened(pool: &PgPool) -> Res<(Books, OrgId)> {
    let (books, org) = books(pool, "none").await?;
    chart(&books, org).await?;
    Ok((books, org))
}

fn sale(day: u8) -> Result<Posting, Refusal> {
    let line = |account: &str, base: i64| Line {
        contact: None,
        account: account.to_owned(),
        currency: "XTS".to_owned(),
        amount: base,
        base,
        dimensions: [None, None, None],
    };
    Ok(Posting {
        book: BookKind::Sales,
        date: Date::new(2026, 11, day)?,
        memo: "Sale".to_owned(),
        lines: vec![line("1100", 300), line("4000", -300)],
    })
}

fn old(from: &str, number: &str) -> Result<Imported, Refusal> {
    Ok(Imported {
        origin: Origin::new(from)?,
        number: number.to_owned(),
        posting: sale(10)?,
    })
}

async fn post(books: &Books, org: OrgId, from: &str) -> Result<String, Error> {
    books.entries().post(org, Origin::new(from)?, sale(24)?, None).await
}

async fn audits(pool: &PgPool, org: OrgId) -> Res<i64> {
    let sql = "SELECT count(*) FROM ledger.audit WHERE org_id = $1";
    Ok(query_scalar(sql).bind(org.get()).fetch_one(pool).await?)
}

async fn raw(pool: &PgPool, sql: &str) -> Result<(), String> {
    let done = raw_sql(sql).execute(pool).await.map(drop);
    done.map_err(|e| e.as_database_error().map_or(e.to_string(), |d| d.message().to_owned()))
}

fn held(month: Month, locked: bool, reason: &str, reopened: u32) -> MonthLock {
    MonthLock {
        month,
        locked,
        reason: reason.to_owned(),
        reopened,
    }
}

#[sqlx::test(migrations = false)]
async fn a_locked_month_refuses_every_posting_naming_it_and_an_import_run_again_writes_nothing(
    pool: PgPool,
) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let november = Month::new(2026, 11)?;
    let sold = post(&books, org, "inv-1").await?;
    let run = vec![old("old-1", "IV-0001")?];
    assert_eq!(books.import_entries(org, "OLD".to_owned(), run.clone()).await?, 1);
    let unreasoned = books.lock_month(org, november, " ".to_owned()).await;
    assert!(
        broke(&unreasoned, Rule::REASON_NEEDED, Some("2026-11")),
        "{unreasoned:?}"
    );
    books.lock_month(org, november, "Closed".to_owned()).await?;
    let before = audits(&pool, org).await?;
    let refused = [
        post(&books, org, "inv-2").await.map(drop),
        books
            .entries()
            .reverse(org, sold.clone(), Date::new(2026, 11, 30)?)
            .await
            .map(drop),
        books
            .import_entries(org, "OLD".to_owned(), vec![old("old-2", "IV-0002")?])
            .await
            .map(drop),
        books.lock_month(org, november, "Again".to_owned()).await,
    ];
    for out in &refused {
        assert!(broke(out, Rule::PERIOD_LOCKED, Some("2026-11")), "{out:?}");
    }
    assert_eq!(books.import_entries(org, "OLD".to_owned(), run).await?, 0);
    assert_eq!(audits(&pool, org).await?, before);
    let bypass = "INSERT INTO ledger.entry (org_id, book, entry_date, memo) \
                  SELECT org_id, 'general', '2026-11-05', 'Raw' FROM ledger.org";
    assert_eq!(raw(&pool, bypass).await, Err("month 2026-11 is locked".to_owned()));
    let december = books.entries().reverse(org, sold, Date::new(2026, 12, 1)?).await?;
    assert_eq!(december, "AR2612-0001");
    assert_eq!(ties(&pool, org).await?, [("receivables", 300, 300), ("payables", 0, 0)]);
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn reopening_needs_a_reason_is_counted_and_lets_the_month_post_again(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let november = Month::new(2026, 11)?;
    let open = books.reopen_month(org, november, "Fix".to_owned()).await;
    assert!(broke(&open, Rule::PERIOD_OPEN, Some("2026-11")), "{open:?}");
    books.lock_month(org, november, "Closed".to_owned()).await?;
    let unreasoned = books.reopen_month(org, november, String::new()).await;
    assert!(
        broke(&unreasoned, Rule::REASON_NEEDED, Some("2026-11")),
        "{unreasoned:?}"
    );
    books.reopen_month(org, november, "Fix a sale".to_owned()).await?;
    assert_eq!(
        books.locked_months(org, None).await?.items,
        [held(november, false, "Fix a sale", 1)]
    );
    assert_eq!(post(&books, org, "inv-1").await?, "AR2611-0001");
    books.lock_month(org, november, "Closed again".to_owned()).await?;
    books.reopen_month(org, november, "Fix another".to_owned()).await?;
    books.lock_month(org, november, "Closed for good".to_owned()).await?;
    assert_eq!(
        books.locked_months(org, None).await?.items,
        [held(november, true, "Closed for good", 2)]
    );
    let tool: Value = serde_json::from_str(&books.call_tool(org, "periods", &[]).await?)?;
    assert_eq!(
        tool.pointer("/items/0"),
        Some(&json!({"month": "2026-11", "locked": true, "reason": "Closed for good", "reopened": 2}))
    );
    let refused = post(&books, org, "inv-2").await;
    assert!(broke(&refused, Rule::PERIOD_LOCKED, Some("2026-11")), "{refused:?}");
    assert_eq!(ties(&pool, org).await?, [("receivables", 300, 300), ("payables", 0, 0)]);
    Ok(())
}

fn state(locked: bool, reason: &str, reopened: u32) -> Value {
    json!({"month": "2026-11-01", "locked": locked, "reason": reason, "reopened": reopened})
}

#[sqlx::test(migrations = false)]
async fn every_periods_write_leaves_exactly_one_audit_row(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let november = Month::new(2026, 11)?;
    for op in common::writes("periods") {
        let log = common::Log::mark(&books, org).await?;
        let (before, after) = match op.name() {
            "period.lock" => {
                books.lock_month(org, november, "Closed".to_owned()).await?;
                (None, state(true, "Closed", 0))
            }
            "period.reopen" => {
                books.reopen_month(org, november, "Fix".to_owned()).await?;
                (Some(state(true, "Closed", 0)), state(false, "Fix", 1))
            }
            other => return Err(format!("{other} has no audit case").into()),
        };
        log.one_more(&books, org, op, "period:2026-11", before, Some(after))
            .await?;
    }
    Ok(())
}
