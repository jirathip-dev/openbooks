use openbooks::testing::{TestHost, TestPack};
use openbooks::{Account, BOOKS, Error, Imported, Line, Openbooks, Posting, Rule, Tools, Totals};
use openbooks_core::BookKind::{General, Receipts, Sales};
use openbooks_core::{AccountType, BookKind, Currency, Date, OrgId, Origin, Period, Refusal};
use serde_json::{Value, json};
use sqlx::PgPool;

mod common;

use common::{Res, person, ties};

type Books = Openbooks<TestHost>;

async fn opened(pool: &PgPool) -> Res<(Books, OrgId)> {
    let tools = Tools::new(&[BOOKS])
        .switch("trial_balance", true)?
        .switch("account_ledger", true)?;
    let books = Openbooks::new(TestHost::new(pool.clone()))
        .pack(TestPack::default())
        .tools(tools)
        .build();
    books.migrate(pool).await?;
    books.host().sign_in(person(1, "ann@example.com")?);
    let org = books
        .create_company("Acme", Currency::new("XTS", 2)?, "none", None)
        .await?;
    for (code, account_type, parent) in [
        ("1000", AccountType::Asset, None),
        ("1010", AccountType::Asset, Some("1000")),
        ("1100", AccountType::Asset, None),
        ("2100", AccountType::Liability, None),
        ("3000", AccountType::Equity, None),
        ("4000", AccountType::Income, None),
        ("5000", AccountType::Expense, None),
    ] {
        let account = Account {
            code: code.to_owned(),
            name: format!("Account {code}"),
            account_type,
            parent: parent.map(str::to_owned),
            active: true,
            currency: None,
        };
        books.save_account(org, account).await?;
    }
    for (role, code) in [("cash", "1000"), ("receivables", "1100"), ("payables", "2100")] {
        books
            .give_role(org, role.to_owned(), Date::new(2026, 1, 1)?, code.to_owned())
            .await?;
    }
    Ok((books, org))
}

fn day(month: u8, day: u8) -> Res<Date> {
    Ok(Date::new(2026, month, day)?)
}

fn line(account: &str, currency: &str, amount: i64, base: i64) -> Line {
    Line {
        account: account.to_owned(),
        currency: currency.to_owned(),
        amount,
        base,
        dimensions: [None, None, None],
    }
}

fn posting(book: BookKind, date: Date, lines: Vec<Line>) -> Posting {
    Posting {
        book,
        date,
        memo: "Test".to_owned(),
        lines,
    }
}

async fn post(books: &Books, org: OrgId, from: &str, posting: Posting) -> Res<String> {
    Ok(books.entries().post(org, Origin::new(from)?, posting, None).await?)
}

async fn posted(books: &Books, org: OrgId) -> Res<()> {
    let base = |account: &str, minor: i64| line(account, "XTS", minor, minor);
    let opening = vec![base("5000", 500), base("3000", -500)];
    post(books, org, "o-1", posting(General, day(10, 15)?, opening)).await?;
    let sale = || vec![base("1100", 1000), base("4000", -1000)];
    let invoice = post(books, org, "s-1", posting(Sales, day(11, 5)?, sale())).await?;
    let receipt = vec![base("1010", 600), line("1100", "XUA", -50, -600)];
    post(books, org, "r-1", posting(Receipts, day(11, 10)?, receipt)).await?;
    books.entries().reverse(org, invoice, day(11, 20)?).await?;
    let later = vec![base("1100", 200), base("4000", -200)];
    post(books, org, "s-2", posting(Sales, day(12, 2)?, later)).await?;
    Ok(())
}

fn november() -> Res<Period> {
    Ok(Period::new(Some(day(11, 1)?), Some(day(11, 30)?))?)
}

#[sqlx::test(migrations = false)]
async fn the_trial_balance_balances_and_each_accounts_closing_is_its_ledgers(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    posted(&books, org).await?;
    let tb = books.trial_balance(org, november()?).await?;
    let rows: Vec<(&str, i64, i64, i64, i64)> = tb
        .accounts
        .iter()
        .map(|b| (b.account.as_str(), b.opening, b.debit, b.credit, b.closing))
        .collect();
    assert_eq!(
        rows,
        [
            ("1010", 0, 600, 0, 600),
            ("1100", 0, 1000, -1600, -600),
            ("3000", -500, 0, 0, -500),
            ("4000", 0, 1000, -1000, 0),
            ("5000", 500, 0, 0, 500),
        ]
    );
    let totals = Totals {
        opening: 0,
        debit: 2600,
        credit: -2600,
        closing: 0,
    };
    assert_eq!(tb.totals, totals);
    for balance in &tb.accounts {
        let lines = books
            .account_ledger(org, balance.account.clone(), november()?, None)
            .await?
            .items;
        let closing = lines.last().map_or(balance.opening, |l| l.balance);
        let opening = lines.first().map_or(balance.opening, |l| l.balance - l.base);
        let debit: i64 = lines.iter().map(|l| l.base.max(0)).sum();
        let credit: i64 = lines.iter().map(|l| l.base.min(0)).sum();
        assert_eq!(
            (opening, debit, credit, closing),
            (balance.opening, balance.debit, balance.credit, balance.closing),
            "{}",
            balance.account
        );
    }
    assert_eq!(ties(&pool, org).await?, (-400, 0));
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn the_trial_balance_as_at_a_day_opens_at_nothing_and_closes_at_zero(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    posted(&books, org).await?;
    let at = books.trial_balance(org, Period::new(None, Some(day(12, 31)?))?).await?;
    let closing: Vec<(&str, i64)> = at.accounts.iter().map(|b| (b.account.as_str(), b.closing)).collect();
    assert_eq!(
        closing,
        [
            ("1010", 600),
            ("1100", -400),
            ("3000", -500),
            ("4000", -200),
            ("5000", 500)
        ]
    );
    assert_eq!((at.totals.opening, at.totals.closing), (0, 0));
    assert_eq!((at.totals.debit, at.totals.credit), (3300, -3300));
    assert_eq!(ties(&pool, org).await?, (-400, 0));
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn an_accounts_ledger_runs_its_balance_in_base_and_in_each_lines_currency(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    posted(&books, org).await?;
    let from = Period::new(Some(day(11, 6)?), None)?;
    let lines = books.account_ledger(org, "1100".to_owned(), from, None).await?;
    let seen: Vec<String> = lines
        .items
        .iter()
        .map(|l| {
            let at = format!("{} {} {} {}", l.seq, l.date, l.number, l.currency);
            format!("{at} {} {} {} {}", l.amount, l.base, l.balance, l.currency_balance)
        })
        .collect();
    assert_eq!(
        seen,
        [
            "2 2026-11-10 RV2611-0001 XUA -50 -600 400 -50",
            "3 2026-11-20 AR2611-0002 XTS -1000 -1000 -600 0",
            "4 2026-12-02 AR2612-0001 XTS 200 200 -400 200",
        ]
    );
    assert_eq!(lines.next, None);
    let tool = books
        .call_tool(org, "account_ledger", &[("account", "1100"), ("from", "2026-11-06")])
        .await?;
    let tool: Value = serde_json::from_str(&tool)?;
    assert_eq!(tool.pointer("/items/0/currency_balance"), Some(&json!(-50)));
    assert_eq!(tool.pointer("/items/2/balance"), Some(&json!(-400)));
    let tb = books
        .call_tool(org, "trial_balance", &[("from", "2026-11-01"), ("to", "2026-11-30")])
        .await?;
    let tb: Value = serde_json::from_str(&tb)?;
    assert_eq!(tb.pointer("/totals/debit"), Some(&json!(2600)));
    assert_eq!(tb.pointer("/accounts/items/1/closing"), Some(&json!(-600)));
    let missing = books
        .account_ledger(org, "9999".to_owned(), Period::default(), None)
        .await;
    assert!(
        common::broke(&missing, Rule::NO_SUCH_ACCOUNT, Some("9999")),
        "{missing:?}"
    );
    let backwards = [("from", "2026-11-30"), ("to", "2026-11-01")];
    let refused = books.call_tool(org, "trial_balance", &backwards).await;
    assert!(
        matches!(refused, Err(Error::Refused(Refusal::BAD_PERIOD))),
        "{refused:?}"
    );
    assert_eq!(ties(&pool, org).await?, (-400, 0));
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_book_for_a_period_lists_its_entries_by_series_then_number(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    posted(&books, org).await?;
    let old = Imported {
        origin: Origin::new("old-1")?,
        number: "ZZ-1".to_owned(),
        posting: posting(
            Sales,
            day(11, 3)?,
            vec![line("1100", "XTS", 70, 70), line("4000", "XTS", -70, -70)],
        ),
    };
    books.import_entries(org, "A0".to_owned(), vec![old]).await?;
    let listed = books.entries().book(org, Sales, november()?, None).await?.items;
    let seen: Vec<(&str, &str)> = listed.iter().map(|e| (e.series.as_str(), e.number.as_str())).collect();
    assert_eq!(seen, [("A0", "ZZ-1"), ("AR", "AR2611-0001"), ("AR", "AR2611-0002")]);
    let tool = books
        .call_tool(org, "entries", &[("book", "sales"), ("from", "2026-12-01")])
        .await?;
    let tool: Value = serde_json::from_str(&tool)?;
    assert_eq!(tool.pointer("/items/0/number"), Some(&json!("AR2612-0001")));
    assert_eq!(tool.pointer("/items/0/series"), Some(&json!("AR")));
    assert_eq!(tool.pointer("/items/1"), None);
    assert_eq!(ties(&pool, org).await?, (-330, 0));
    Ok(())
}
