use openbooks::testing::TestHost;
use openbooks::{Account, Error, Imported, Line, Openbooks, Posting, Rule, SignedIn, Via};
use openbooks_core::BookKind::{General, Payments, Purchases, Receipts, Sales};
use openbooks_core::{AccountType, BookKind, Date, IdempotencyKey, OrgId, Origin, Period};
use serde_json::{Value, json};
use sqlx::{PgPool, query_scalar};

mod common;

use common::{Res, books, person, ties};

type Books = Openbooks<TestHost>;

async fn opened(pool: &PgPool) -> Res<(Books, OrgId)> {
    let (books, org) = books(pool, "none").await?;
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
    books
        .save_value(org, 1, "P1".to_owned(), "Project one".to_owned(), true)
        .await?;
    books.require_dimension(org, "5000".to_owned(), 1, true).await?;
    Ok((books, org))
}

fn line(account: &str, base: i64) -> Line {
    let project = (account == "5000").then(|| "P1".to_owned());
    Line {
        account: account.to_owned(),
        currency: "XTS".to_owned(),
        amount: base,
        base,
        dimensions: [project, None, None],
    }
}

fn posting(book: BookKind, lines: &[(&str, i64)]) -> Res<Posting> {
    Ok(Posting {
        book,
        date: Date::new(2026, 11, 24)?,
        memo: "Test".to_owned(),
        lines: lines.iter().map(|(a, b)| line(a, *b)).collect(),
    })
}

fn origin(text: &str) -> Res<Origin> {
    Ok(Origin::new(text)?)
}

async fn audits(pool: &PgPool, org: OrgId) -> Res<i64> {
    let sql = "SELECT count(*) FROM ledger.audit WHERE org_id = $1";
    Ok(query_scalar(sql).bind(org.get()).fetch_one(pool).await?)
}

async fn post(books: &Books, org: OrgId, from: &str, posting: Posting) -> Result<String, Error> {
    let from = Origin::new(from)?;
    books.entries().post(org, from, posting, None).await
}

type Case = (BookKind, [(&'static str, i64); 2], Rule, Option<&'static str>);

const WRONG: [Case; 10] = [
    (General, [("1000", 500), ("3000", -500)], Rule::NO_CASH, Some("general")),
    (
        Purchases,
        [("5000", 500), ("1010", -500)],
        Rule::NO_CASH,
        Some("purchases"),
    ),
    (Sales, [("1010", 500), ("4000", -500)], Rule::NO_CASH, Some("sales")),
    (
        Receipts,
        [("5000", 500), ("3000", -500)],
        Rule::CASH_NEEDED,
        Some("receipts"),
    ),
    (
        Payments,
        [("5000", 500), ("3000", -500)],
        Rule::CASH_NEEDED,
        Some("payments"),
    ),
    (
        General,
        [("1100", 500), ("4000", -500)],
        Rule::CONTROL_BOOK,
        Some("1100"),
    ),
    (Sales, [("5000", 500), ("2100", -500)], Rule::CONTROL_BOOK, Some("2100")),
    (
        Purchases,
        [("1100", 500), ("2100", -500)],
        Rule::CONTROL_BOOK,
        Some("1100"),
    ),
    (General, [("5000", 500), ("3000", -499)], Rule::UNBALANCED, Some("1")),
    (
        General,
        [("9999", 500), ("3000", -500)],
        Rule::NO_SUCH_ACCOUNT,
        Some("9999"),
    ),
];

fn wrong_lines() -> Res<Vec<(Posting, Rule, Option<&'static str>)>> {
    let with = |changed: Line| -> Res<Posting> {
        let mut entry = posting(General, &[("3000", -500)])?;
        entry.lines.push(changed);
        Ok(entry)
    };
    let off_base = Line {
        amount: 501,
        ..line("5000", 500)
    };
    let unknown = [Some("P9".to_owned()), None, None];
    let mut wrong = vec![
        (posting(General, &[])?, Rule::NO_LINES, None),
        (with(off_base)?, Rule::BASE_VALUE, Some("XTS")),
        (
            with(Line {
                dimensions: unknown,
                ..line("5000", 500)
            })?,
            Rule::NO_SUCH_VALUE,
            Some("1:P9"),
        ),
        (
            with(Line {
                dimensions: [None, None, None],
                ..line("5000", 500)
            })?,
            Rule::DIMENSION_MISSING,
            Some("5000"),
        ),
    ];
    for (book, lines, rule, subject) in WRONG {
        wrong.push((posting(book, &lines)?, rule, subject));
    }
    Ok(wrong)
}

#[sqlx::test(migrations = false)]
async fn each_books_rule_refuses_a_wrong_entry_and_a_right_one_takes_its_books_next_number(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let before = audits(&pool, org).await?;
    for (n, (wrong, rule, subject)) in wrong_lines()?.into_iter().enumerate() {
        let out = post(&books, org, &format!("wrong-{n}"), wrong).await;
        assert!(common::broke(&out, rule, subject), "{n}: {out:?}");
    }
    assert_eq!(audits(&pool, org).await?, before);
    for (book, lines, number) in [
        (General, [("5000", 500), ("3000", -500)], "JV2611-0001"),
        (Sales, [("1100", 1000), ("4000", -1000)], "AR2611-0001"),
        (Receipts, [("1010", 600), ("1100", -600)], "RV2611-0001"),
        (Purchases, [("5000", 300), ("2100", -300)], "AP2611-0001"),
        (Payments, [("2100", 100), ("1000", -100)], "PV2611-0001"),
    ] {
        let posted = post(&books, org, number, posting(book, &lines)?).await?;
        assert_eq!(posted, number);
    }
    assert_eq!(ties(&pool, org).await?, (400, -200));
    Ok(())
}

fn old(from: &str, number: &str, book: BookKind, lines: &[(&str, i64)]) -> Res<Imported> {
    Ok(Imported {
        origin: origin(from)?,
        number: number.to_owned(),
        posting: posting(book, lines)?,
    })
}

#[sqlx::test(migrations = false)]
async fn an_import_run_twice_writes_once_and_a_changed_entry_is_refused(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let run = vec![
        old("old-1", "JV-0042", BookKind::General, &[("5000", 500), ("3000", -500)])?,
        old("old-2", "IV-0007", BookKind::Sales, &[("1100", 800), ("4000", -800)])?,
    ];
    assert_eq!(books.import_entries(org, "OLD".to_owned(), run.clone()).await?, 2);
    let once = audits(&pool, org).await?;
    assert_eq!(books.import_entries(org, "OLD".to_owned(), run.clone()).await?, 0);
    let mut changed = run.clone();
    if let Some(first) = changed.first_mut() {
        first.posting.memo = "Changed".to_owned();
    }
    let refused = books.import_entries(org, "OLD".to_owned(), changed).await;
    assert!(
        common::broke(&refused, Rule::IMPORT_CHANGED, Some("old-1")),
        "{refused:?}"
    );
    assert_eq!(audits(&pool, org).await?, once);
    let kept = books.entries().entry(org, "JV-0042".to_owned()).await?.entry;
    assert_eq!((kept.imported, kept.origin.as_deref()), (true, Some("old-1")));
    let series = books.series(org, None).await?.items;
    let imported = series.iter().find(|s| s.code == "OLD").ok_or("no OLD series")?;
    assert_eq!((imported.imported, imported.book), (true, None));
    let new = post(
        &books,
        org,
        "new-1",
        posting(BookKind::General, &[("5000", 1), ("3000", -1)])?,
    )
    .await?;
    assert_eq!(new, "JV2611-0001");
    for (series, entry, rule, subject) in [
        (
            "JV",
            old("old-3", "X-1", BookKind::General, &[("5000", 1), ("3000", -1)])?,
            Rule::NOT_IMPORTED,
            "JV",
        ),
        (
            "OLD",
            old("old-4", "JV2611-0001", BookKind::General, &[("5000", 1), ("3000", -1)])?,
            Rule::NUMBER_TAKEN,
            "JV2611-0001",
        ),
        (
            "OLD",
            old("old-5", "X-5", BookKind::General, &[("1000", 1), ("3000", -1)])?,
            Rule::NO_CASH,
            "general",
        ),
    ] {
        let out = books.import_entries(org, series.to_owned(), vec![entry]).await;
        assert!(common::broke(&out, rule, Some(subject)), "{out:?}");
    }
    assert_eq!(ties(&pool, org).await?, (800, 0));
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_reversal_goes_in_the_same_book_under_the_next_number_and_names_what_it_reverses(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let sale = post(
        &books,
        org,
        "inv-1",
        posting(BookKind::Sales, &[("1100", 1000), ("4000", -1000)])?,
    )
    .await?;
    let day = Date::new(2026, 11, 30)?;
    let reversal = books.entries().reverse(org, sale.clone(), day).await?;
    assert_eq!((sale.as_str(), reversal.as_str()), ("AR2611-0001", "AR2611-0002"));
    let reversed = books.entries().entry(org, reversal.clone()).await?;
    assert_eq!(reversed.entry.book, BookKind::Sales);
    assert_eq!(reversed.entry.reverses.as_deref(), Some("AR2611-0001"));
    assert_eq!(reversed.entry.memo, "Reverses AR2611-0001");
    assert_eq!(reversed.lines, [line("1100", -1000), line("4000", 1000)]);
    let original = books.entries().entry(org, sale.clone()).await?.entry;
    assert_eq!(original.reversed_by.as_deref(), Some("AR2611-0002"));
    let twice = books.entries().reverse(org, sale.clone(), day).await;
    assert!(common::broke(&twice, Rule::REVERSED, Some("AR2611-0001")), "{twice:?}");
    let missing = books.entries().reverse(org, "ZZ-1".to_owned(), day).await;
    assert!(
        common::broke(&missing, Rule::NO_SUCH_ENTRY, Some("ZZ-1")),
        "{missing:?}"
    );
    let listed = books
        .entries()
        .book(org, BookKind::Sales, Period::default(), None)
        .await?
        .items;
    let numbers: Vec<&str> = listed.iter().map(|e| e.number.as_str()).collect();
    assert_eq!(numbers, ["AR2611-0001", "AR2611-0002"]);
    assert_eq!(ties(&pool, org).await?, (0, 0));
    Ok(())
}

async fn via(pool: &PgPool) -> Res<Vec<String>> {
    let sql = "SELECT via FROM ledger.audit WHERE action = 'entry.post' ORDER BY seq";
    Ok(query_scalar(sql).fetch_all(pool).await?)
}

#[sqlx::test(migrations = false)]
async fn a_hosts_and_a_packs_entry_post_once_and_read_back_by_book_and_number(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let ann = person(1, "ann@example.com")?;
    let host = SignedIn {
        via: Via::Host(origin("shop")?),
        ..ann.clone()
    };
    books.host().sign_in(host);
    let key = Some(IdempotencyKey::new("sale-1")?);
    let sale = || posting(BookKind::Sales, &[("1100", 700), ("4000", -700)]);
    let first = books
        .entries()
        .post(org, origin("inv-1")?, sale()?, key.clone())
        .await?;
    let again = books.entries().post(org, origin("inv-1")?, sale()?, key).await?;
    assert_eq!((first.as_str(), again.as_str()), ("AR2611-0001", "AR2611-0001"));
    let taken = books.entries().post(org, origin("inv-1")?, sale()?, None).await;
    assert!(common::broke(&taken, Rule::ORIGIN_TAKEN, Some("inv-1")), "{taken:?}");
    books.host().sign_in(SignedIn { via: Via::Pack, ..ann });
    let pack = books.entries().post(org, origin("pack-1")?, sale()?, None).await?;
    assert_eq!(pack, "AR2611-0002");
    assert_eq!(via(&pool).await?, ["host", "pack"]);
    let page = books
        .entries()
        .book(org, BookKind::Sales, Period::default(), None)
        .await?;
    assert_eq!(page.items.len(), 2);
    let tool = books.call_tool(org, "entries", &[("book", "sales")]).await?;
    let tool: Value = serde_json::from_str(&tool)?;
    assert_eq!(tool.pointer("/items/1/number"), Some(&json!("AR2611-0002")));
    let one = books.call_tool(org, "entry", &[("number", "AR2611-0001")]).await?;
    let one: Value = serde_json::from_str(&one)?;
    assert_eq!(one.pointer("/entry/origin"), Some(&json!("inv-1")));
    assert_eq!(
        one.pointer("/lines/items/0"),
        Some(&json!({"account": "1100", "currency": "XTS", "amount": 700, "base": 700}))
    );
    assert_eq!(ties(&pool, org).await?, (1400, 0));
    Ok(())
}

fn state(number: &str, series: &str, origin: Option<&str>, reverses: Option<&str>, sign: i64) -> Value {
    let line = |account: &str, minor: i64| json!({"account": account, "currency": "XTS", "amount": minor, "base": minor, "dimensions": null});
    let (date, memo) = match reverses {
        Some(of) => ("2026-11-30", format!("Reverses {of}")),
        None => ("2026-11-24", "Test".to_owned()),
    };
    json!({
        "number": number, "book": "sales", "date": date, "memo": memo, "origin": origin, "series": series,
        "reverses": reverses, "lines": [line("1100", 700 * sign), line("4000", -700 * sign)],
    })
}

#[sqlx::test(migrations = false)]
async fn every_entries_write_leaves_exactly_one_audit_row(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let sale = || posting(BookKind::Sales, &[("1100", 700), ("4000", -700)]);
    for op in common::writes("entries") {
        let log = common::Log::mark(&books, org).await?;
        let (record, after) = match op.name() {
            "entry.post" => {
                post(&books, org, "inv-9", sale()?).await?;
                ("entry:inv-9", state("AR2611-0001", "AR", Some("inv-9"), None, 1))
            }
            "entry.import" => {
                let imported = Imported {
                    origin: origin("old-9")?,
                    number: "OLD-9".to_owned(),
                    posting: sale()?,
                };
                books.import_entries(org, "OLD".to_owned(), vec![imported]).await?;
                ("entry:old-9", state("OLD-9", "OLD", Some("old-9"), None, 1))
            }
            "entry.reverse" => {
                let day = Date::new(2026, 11, 30)?;
                books.entries().reverse(org, "AR2611-0001".to_owned(), day).await?;
                let after = state("AR2611-0002", "AR", None, Some("AR2611-0001"), -1);
                ("reversal:AR2611-0001", after)
            }
            other => return Err(format!("{other} has no audit case").into()),
        };
        log.one_more(&books, org, op, record, None, Some(after)).await?;
    }
    assert_eq!(ties(&pool, org).await?, (700, 0));
    Ok(())
}
