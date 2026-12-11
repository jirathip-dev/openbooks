use openbooks::testing::TestHost;
use openbooks::{Error, FiscalYear, Line, Openbooks, Posting, Rule};
use openbooks_core::{BookKind, Date, Month, OrgId, Origin, Period, Refusal, Role, Word};
use serde_json::{Value, json};
use sqlx::{PgPool, raw_sql};

use super::common;

use common::{Res, books, broke, chart, email, person, ties};

type Books = Openbooks<TestHost>;

async fn opened(pool: &PgPool) -> Res<(Books, OrgId)> {
    let (books, org) = books(pool, "none").await?;
    chart(&books, org).await?;
    books
        .save_value(org, 1, "P1".to_owned(), "Project one".to_owned(), true)
        .await?;
    books
        .give_role(
            org,
            "retained_earnings".to_owned(),
            Date::new(2020, 1, 1)?,
            "3000".to_owned(),
        )
        .await?;
    books
        .add_member(org, email("bob@example.com")?, Role::Owner, None)
        .await?;
    books
        .change_role(org, email("ann@example.com")?, Role::Accountant)
        .await?;
    Ok((books, org))
}

fn line(account: &str, base: i64, project: Option<&str>) -> Line {
    Line {
        account: account.to_owned(),
        contact: None,
        currency: "XTS".to_owned(),
        amount: base,
        base,
        dimensions: [project.map(str::to_owned), None, None],
    }
}

async fn sell(books: &Books, org: OrgId, origin: &str, on: Date, amount: i64) -> Result<String, Error> {
    let posting = Posting {
        book: BookKind::Sales,
        date: on,
        memo: "Sale".to_owned(),
        lines: vec![line("1100", amount, None), line("4000", -amount, None)],
    };
    books.entries().post(org, Origin::new(origin)?, posting, None).await
}

async fn buy(books: &Books, org: OrgId, origin: &str, on: Date) -> Result<String, Error> {
    let posting = Posting {
        book: BookKind::Purchases,
        date: on,
        memo: "Purchase".to_owned(),
        lines: vec![
            line("5000", 300, Some("P1")),
            line("5000", 100, None),
            line("2100", -400, None),
        ],
    };
    books.entries().post(org, Origin::new(origin)?, posting, None).await
}

fn day(year: u16, month: u8, day: u8) -> Result<Date, Refusal> {
    Date::new(year, month, day)
}

async fn held_at(books: &Books, org: OrgId, account: &str, on: Date) -> Res<i64> {
    let period = Period::new(None, Some(on))?;
    let lines = books.account_ledger(org, account.to_owned(), period, None).await?.items;
    Ok(lines.last().map_or(0, |l| l.balance))
}

async fn trial(books: &Books, org: OrgId, to: Date) -> Res<Vec<(String, i64)>> {
    let found = books.trial_balance(org, Period::new(None, Some(to))?).await?;
    Ok(found.accounts.into_iter().map(|b| (b.account, b.closing)).collect())
}

async fn general(books: &Books, org: OrgId, year: u16) -> Res<Vec<(String, Option<String>)>> {
    let period = Period::new(Some(day(year, 1, 1)?), Some(day(year, 12, 31)?))?;
    let found = books.entries().book(org, BookKind::General, period, None).await?;
    Ok(found.items.into_iter().map(|e| (e.number, e.reverses)).collect())
}

fn owned(rows: &[(&str, i64)]) -> Vec<(String, i64)> {
    rows.iter().map(|(a, n)| ((*a).to_owned(), *n)).collect()
}

fn year(year: u16, closed: bool, reason: Option<&str>, reopened: u32) -> FiscalYear {
    FiscalYear {
        year,
        closed,
        reason: reason.map(str::to_owned),
        reopened,
    }
}

async fn raw(pool: &PgPool, sql: &str) -> Result<(), String> {
    let done = raw_sql(sql).execute(pool).await.map(drop);
    done.map_err(|e| e.as_database_error().map_or(e.to_string(), |d| d.message().to_owned()))
}

async fn closed_2026(pool: &PgPool) -> Res<(Books, OrgId)> {
    let (books, org) = opened(pool).await?;
    sell(&books, org, "inv-1", day(2026, 3, 10)?, 1000).await?;
    buy(&books, org, "bill-1", day(2026, 6, 5)?).await?;
    books
        .lock_month(org, Month::new(2026, 12)?, "December done".to_owned())
        .await?;
    books.close_year(org, 2026).await?;
    Ok((books, org))
}

#[sqlx::test(migrations = false)]
async fn closing_zeroes_income_and_expense_into_retained_earnings_and_the_years_report_leaves_it_out(
    pool: PgPool,
) -> Res<()> {
    let (books, org) = closed_2026(&pool).await?;
    let end = day(2026, 12, 31)?;
    for (account, held) in [("4000", 0), ("5000", 0), ("3000", -600)] {
        assert_eq!(held_at(&books, org, account, end).await?, held, "{account}");
    }
    let closing = books.entries().entry(org, "JV2612-0001".to_owned()).await?;
    assert_eq!(
        (closing.entry.date, closing.entry.memo.as_str(), closing.lines),
        (
            end,
            "Closes year 2026",
            vec![
                line("4000", 1000, None),
                line("5000", -300, Some("P1")),
                line("5000", -100, None),
                line("3000", -600, None),
            ]
        )
    );
    assert_eq!(
        trial(&books, org, end).await?,
        owned(&[("1100", 1000), ("2100", -400), ("4000", -1000), ("5000", 400)])
    );
    assert_eq!(
        trial(&books, org, day(2027, 1, 1)?).await?,
        owned(&[("1100", 1000), ("2100", -400), ("3000", -600), ("4000", 0), ("5000", 0)])
    );
    assert_eq!(
        ties(&pool, org).await?,
        [("receivables", 1000, 1000), ("payables", -400, -400)]
    );
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_closed_year_posts_its_close_once_and_refuses_postings_month_reopens_and_bypasses(pool: PgPool) -> Res<()> {
    let (books, org) = closed_2026(&pool).await?;
    let again = books.close_year(org, 2026).await;
    assert!(broke(&again, Rule::YEAR_CLOSED, Some("2026")), "{again:?}");
    assert_eq!(general(&books, org, 2026).await?.len(), 1);
    let refused = sell(&books, org, "inv-2", day(2026, 7, 1)?, 50).await;
    assert!(broke(&refused, Rule::YEAR_CLOSED, Some("2026")), "{refused:?}");
    books.host().sign_in(person(2, "bob@example.com")?);
    let month = books.reopen_month(org, Month::new(2026, 7)?, "Fix".to_owned()).await;
    assert!(broke(&month, Rule::YEAR_CLOSED, Some("2026")), "{month:?}");
    let reversed = books
        .entries()
        .reverse(org, "JV2612-0001".to_owned(), day(2027, 1, 2)?)
        .await;
    assert!(
        broke(&reversed, Rule::CLOSING_ENTRY, Some("JV2612-0001")),
        "{reversed:?}"
    );
    let months = books.locked_months(org, None).await?.items;
    let reasons: Vec<(String, bool, &str)> = months
        .iter()
        .map(|m| (m.month.to_string(), m.locked, m.reason.as_str()))
        .collect();
    let mut wanted: Vec<(String, bool, &str)> = (1..=11)
        .map(|m| (format!("2026-{m:02}"), true, "Year 2026 closed"))
        .collect();
    wanted.push(("2026-12".to_owned(), true, "December done"));
    assert_eq!(reasons, wanted);
    assert_eq!(books.years(org, None).await?.items, [year(2026, true, None, 0)]);
    let bypass = "INSERT INTO ledger.entry (org_id, book, entry_date, memo) \
                  SELECT org_id, 'general', '2026-12-31', 'Raw' FROM ledger.org";
    assert_eq!(raw(&pool, bypass).await, Err("year 2026 is closed".to_owned()));
    let early = "INSERT INTO ledger.entry (org_id, book, entry_date, memo, closes) \
                 SELECT org_id, 'general', '2027-12-31', 'Raw', 2027 FROM ledger.org";
    assert_eq!(raw(&pool, early).await, Err("year 2027 is not closed".to_owned()));
    assert_eq!(
        ties(&pool, org).await?,
        [("receivables", 1000, 1000), ("payables", -400, -400)]
    );
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_year_closes_only_after_the_year_before_and_reopens_only_while_the_year_after_is_open(
    pool: PgPool,
) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    sell(&books, org, "inv-1", day(2025, 5, 1)?, 200).await?;
    sell(&books, org, "inv-2", day(2026, 5, 1)?, 300).await?;
    let early = books.close_year(org, 2026).await;
    assert!(broke(&early, Rule::EARLIER_YEAR_OPEN, Some("2025")), "{early:?}");
    books.close_year(org, 2025).await?;
    books.close_year(org, 2026).await?;
    assert_eq!(held_at(&books, org, "3000", day(2026, 12, 31)?).await?, -500);
    books.host().sign_in(person(2, "bob@example.com")?);
    let late = books.reopen_year(org, 2025, "Fix".to_owned()).await;
    assert!(broke(&late, Rule::LATER_YEAR_CLOSED, Some("2026")), "{late:?}");
    books.reopen_year(org, 2026, "Fix 2026".to_owned()).await?;
    books.reopen_year(org, 2025, "Fix 2025".to_owned()).await?;
    assert_eq!(
        books.years(org, None).await?.items,
        [
            year(2025, false, Some("Fix 2025"), 1),
            year(2026, false, Some("Fix 2026"), 1)
        ]
    );
    let tool: Value = serde_json::from_str(&books.call_tool(org, "years", &[]).await?)?;
    assert_eq!(
        tool.pointer("/items/0"),
        Some(&json!({"year": 2025, "closed": false, "reason": "Fix 2025", "reopened": 1}))
    );
    assert_eq!(ties(&pool, org).await?, [("receivables", 500, 500), ("payables", 0, 0)]);
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn only_an_owner_reopens_with_a_reason_reversing_the_close_and_the_months_stay_locked(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    sell(&books, org, "inv-1", day(2026, 3, 10)?, 1000).await?;
    let open = books.reopen_year(org, 2026, "Fix".to_owned()).await;
    assert!(matches!(open, Err(Error::Forbidden { word: Word::Own })), "{open:?}");
    books.close_year(org, 2026).await?;
    let accountant = books.reopen_year(org, 2026, "Fix".to_owned()).await;
    assert!(
        matches!(accountant, Err(Error::Forbidden { word: Word::Own })),
        "{accountant:?}"
    );
    books.host().sign_in(person(2, "bob@example.com")?);
    let unreasoned = books.reopen_year(org, 2026, " ".to_owned()).await;
    assert!(
        broke(&unreasoned, Rule::YEAR_REASON_NEEDED, Some("2026")),
        "{unreasoned:?}"
    );
    books.reopen_year(org, 2026, "Missed a sale".to_owned()).await?;
    let open = books.reopen_year(org, 2026, "Again".to_owned()).await;
    assert!(broke(&open, Rule::YEAR_OPEN, Some("2026")), "{open:?}");
    assert_eq!(
        general(&books, org, 2026).await?,
        [
            ("JV2612-0001".to_owned(), None),
            ("JV2612-0002".to_owned(), Some("JV2612-0001".to_owned()))
        ]
    );
    assert_eq!(held_at(&books, org, "4000", day(2026, 12, 31)?).await?, -1000);
    let locked = sell(&books, org, "inv-2", day(2026, 11, 20)?, 500).await;
    assert!(broke(&locked, Rule::PERIOD_LOCKED, Some("2026-11")), "{locked:?}");
    books
        .reopen_month(org, Month::new(2026, 11)?, "Missed a sale".to_owned())
        .await?;
    sell(&books, org, "inv-2", day(2026, 11, 20)?, 500).await?;
    books.close_year(org, 2026).await?;
    assert_eq!(held_at(&books, org, "4000", day(2026, 12, 31)?).await?, 0);
    assert_eq!(held_at(&books, org, "3000", day(2026, 12, 31)?).await?, -1500);
    assert_eq!(
        books.years(org, None).await?.items,
        [year(2026, true, Some("Missed a sale"), 1)]
    );
    assert_eq!(
        ties(&pool, org).await?,
        [("receivables", 1500, 1500), ("payables", 0, 0)]
    );
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_year_with_a_result_and_no_retained_earnings_account_does_not_close(pool: PgPool) -> Res<()> {
    let (books, org) = books(&pool, "none").await?;
    chart(&books, org).await?;
    sell(&books, org, "inv-1", day(2026, 3, 10)?, 1000).await?;
    let out = books.close_year(org, 2026).await;
    assert!(broke(&out, Rule::NO_RETAINED_EARNINGS, Some("2026")), "{out:?}");
    assert_eq!(books.years(org, None).await?.items, []);
    assert_eq!(
        ties(&pool, org).await?,
        [("receivables", 1000, 1000), ("payables", 0, 0)]
    );
    Ok(())
}

fn state(closed: bool, reason: Option<&str>, reopened: u32) -> Value {
    json!({"year": 2026, "closed": closed, "reason": reason, "reopened": reopened})
}

#[sqlx::test(migrations = false)]
async fn every_years_write_leaves_exactly_one_audit_row(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    sell(&books, org, "inv-1", day(2026, 3, 10)?, 1000).await?;
    books.host().sign_in(person(2, "bob@example.com")?);
    for op in common::writes("years") {
        let log = common::Log::mark(&books, org).await?;
        let (before, after) = match op.name() {
            "year.close" => {
                books.close_year(org, 2026).await?;
                (None, state(true, None, 0))
            }
            "year.reopen" => {
                books.reopen_year(org, 2026, "Fix".to_owned()).await?;
                (Some(state(true, None, 0)), state(false, Some("Fix"), 1))
            }
            other => return Err(format!("{other} has no audit case").into()),
        };
        log.one_more(&books, org, op, "year:2026", before, Some(after)).await?;
    }
    assert_eq!(
        ties(&pool, org).await?,
        [("receivables", 1000, 1000), ("payables", 0, 0)]
    );
    Ok(())
}
