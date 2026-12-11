use std::future::{Future, poll_fn};
use std::pin::pin;
use std::task::Poll;

use openbooks::{Book, Error, NumberSeries, Rule};
use openbooks_core::{BookKind, Date, Email, IdempotencyKey, OrgId, Role, Word};
use openbooks_db::books::take_number;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, query_scalar, raw_sql};

use super::common;

use common::{Res, books, person};

async fn audits(pool: &PgPool, org: OrgId) -> Res<i64> {
    let sql = "SELECT count(*) FROM ledger.audit WHERE org_id = $1";
    Ok(query_scalar(sql).bind(org.get()).fetch_one(pool).await?)
}

async fn given(pool: &PgPool, org: OrgId) -> Res<Vec<String>> {
    let sql = "SELECT number FROM ledger.number WHERE org_id = $1 ORDER BY number";
    Ok(query_scalar(sql).bind(org.get()).fetch_all(pool).await?)
}

fn november() -> Res<Date> {
    Ok(Date::new(2026, 11, 24)?)
}

async fn take(db: &mut PgConnection, org: OrgId, document: &str, book: Option<BookKind>) -> Res<String> {
    let number = take_number(db, org, Some(document), book, november()?).await?;
    Ok(number.ok_or("no series")?)
}

async fn approve(pool: &PgPool, org: OrgId) -> Res<String> {
    let mut tx = pool.begin().await?;
    let number = take(&mut tx, org, "journal", Some(BookKind::General)).await?;
    tx.commit().await?;
    Ok(number)
}

async fn until_blocked_by(pool: &PgPool, holder: i32) -> Res<()> {
    let sql = format!(
        "DO $$ DECLARE deadline timestamptz := clock_timestamp() + interval '30 seconds'; BEGIN \
         WHILE NOT EXISTS (SELECT 1 FROM pg_stat_activity WHERE {holder} = ANY (pg_blocking_pids(pid))) LOOP \
         IF clock_timestamp() > deadline THEN RAISE EXCEPTION 'nothing waited on backend {holder}'; END IF; \
         PERFORM pg_stat_clear_snapshot(), pg_sleep(0.01); END LOOP; END $$"
    );
    raw_sql(&sql).execute(pool).await?;
    Ok(())
}

async fn both<A: Future, B: Future>(a: A, b: B) -> Option<(A::Output, B::Output)> {
    let (mut a, mut b) = (pin!(a), pin!(b));
    let (mut left, mut right) = (None, None);
    poll_fn(|cx| {
        if left.is_none()
            && let Poll::Ready(out) = a.as_mut().poll(cx)
        {
            left = Some(out);
        }
        if right.is_none()
            && let Poll::Ready(out) = b.as_mut().poll(cx)
        {
            right = Some(out);
        }
        if left.is_some() && right.is_some() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    left.zip(right)
}

#[sqlx::test(migrations = false)]
async fn two_concurrent_approvals_take_consecutive_numbers_and_a_rolled_back_one_burns_none(pool: PgPool) -> Res<()> {
    let (_books, org) = books(&pool, "none").await?;
    let mut first = pool.begin().await?;
    assert_eq!(
        take(&mut first, org, "journal", Some(BookKind::General)).await?,
        "JV2611-0001"
    );
    let holder: i32 = query_scalar("SELECT pg_backend_pid()").fetch_one(&mut *first).await?;
    let finish_first = async {
        until_blocked_by(&pool, holder).await?;
        first.commit().await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let (finished, second) = both(finish_first, approve(&pool, org)).await.ok_or("unfinished")?;
    finished?;
    assert_eq!(second?, "JV2611-0002");
    let mut undone = pool.begin().await?;
    assert_eq!(
        take(&mut undone, org, "journal", Some(BookKind::General)).await?,
        "JV2611-0003"
    );
    undone.rollback().await?;
    assert_eq!(approve(&pool, org).await?, "JV2611-0003");
    let mut december = pool.begin().await?;
    let next = take_number(
        &mut december,
        org,
        Some("journal"),
        Some(BookKind::General),
        Date::new(2026, 12, 1)?,
    )
    .await?;
    december.commit().await?;
    assert_eq!(next.as_deref(), Some("JV2612-0001"));
    assert_eq!(
        given(&pool, org).await?,
        ["JV2611-0001", "JV2611-0002", "JV2611-0003", "JV2612-0001"]
    );
    Ok(())
}

fn book(kind: BookKind, code: &str, order: u16, name: &str) -> Book {
    Book {
        kind,
        code: code.to_owned(),
        order,
        name: name.to_owned(),
    }
}

#[sqlx::test(migrations = false)]
async fn a_company_starts_with_its_packs_five_books_and_renaming_one_changes_no_number_given(pool: PgPool) -> Res<()> {
    let (books, org) = books(&pool, "test").await?;
    let started = books.books(org).await?.items;
    assert_eq!(
        started,
        [
            book(BookKind::General, "JV", 1, "General journal"),
            book(BookKind::Receipts, "RV", 2, "Receipts"),
            book(BookKind::Payments, "PV", 3, "Payments"),
            book(BookKind::Purchases, "AP", 4, "Purchases"),
            book(BookKind::Sales, "AR", 5, "Sales"),
        ]
    );
    let mut tx = pool.begin().await?;
    let numbers = [
        take(&mut tx, org, "invoice", Some(BookKind::Sales)).await?,
        take(&mut tx, org, "credit_note", Some(BookKind::Sales)).await?,
        take(&mut tx, org, "quotation", None).await?,
    ];
    assert_eq!(take_number(&mut tx, org, Some("order"), None, november()?).await?, None);
    tx.commit().await?;
    assert_eq!(numbers, ["TI2611-0001", "AR2611-0001", "QT2611-0001"]);
    let before = audits(&pool, org).await?;
    books
        .save_book(org, book(BookKind::Sales, "SL", 1, "Sales book"))
        .await?;
    let taken = books.save_book(org, book(BookKind::General, "SL", 2, "General")).await;
    assert!(common::broke(&taken, Rule::CODE_TAKEN, Some("SL")), "{taken:?}");
    let bad = books.save_book(org, book(BookKind::General, "J-V", 2, "General")).await;
    assert!(common::broke(&bad, Rule::BAD_CODE, Some("\"J-V\"")), "{bad:?}");
    assert_eq!(audits(&pool, org).await?, before + 1);
    let listed = books.books(org).await?.items;
    assert!(
        listed.contains(&book(BookKind::Sales, "SL", 1, "Sales book")),
        "{listed:?}"
    );
    assert_eq!(given(&pool, org).await?, ["AR2611-0001", "QT2611-0001", "TI2611-0001"]);
    let mut tx = pool.begin().await?;
    let next = take(&mut tx, org, "credit_note", Some(BookKind::Sales)).await?;
    tx.commit().await?;
    assert_eq!(next, "AR2611-0002");
    let after: String = query_scalar(
        "SELECT after::text FROM ledger.audit WHERE org_id = $1 AND action = 'book.save' ORDER BY seq DESC LIMIT 1",
    )
    .bind(org.get())
    .fetch_one(&pool)
    .await?;
    assert!(after.contains("\"code\": \"SL\""), "{after}");
    Ok(())
}

fn series(code: &str, book: Option<BookKind>, document: Option<&str>, year_offset: u16) -> NumberSeries {
    NumberSeries {
        code: code.to_owned(),
        book,
        document: document.map(str::to_owned),
        year_offset,
        imported: false,
    }
}

#[sqlx::test(migrations = false)]
async fn two_series_cannot_share_a_code_and_a_year_offset_stays_once_numbers_are_given(pool: PgPool) -> Res<()> {
    let (books, org) = books(&pool, "test").await?;
    let before = audits(&pool, org).await?;
    let receipt = Some(BookKind::Receipts);
    let key = IdempotencyKey::new("series-1")?;
    for _ in 0..2 {
        books
            .add_series(org, "OR".into(), "receipt".into(), receipt, 0, Some(key.clone()))
            .await?;
    }
    let shared = books
        .add_series(org, "OR".into(), "deposit".into(), receipt, 0, None)
        .await;
    assert!(common::broke(&shared, Rule::CODE_TAKEN, Some("OR")), "{shared:?}");
    let book_code = books
        .add_series(org, "TI".into(), "deposit".into(), receipt, 0, None)
        .await;
    assert!(common::broke(&book_code, Rule::CODE_TAKEN, Some("TI")), "{book_code:?}");
    let twice = books
        .add_series(org, "OR2".into(), "invoice".into(), None, 0, None)
        .await;
    assert!(
        common::broke(&twice, Rule::DOCUMENT_HAS_SERIES, Some("invoice")),
        "{twice:?}"
    );
    books.set_year_offset(org, "OR".into(), 543).await?;
    assert_eq!(audits(&pool, org).await?, before + 2);
    assert_eq!(
        books.series(org, None).await?.items,
        [
            series("AP", Some(BookKind::Purchases), None, 0),
            series("AR", Some(BookKind::Sales), None, 0),
            series("JV", Some(BookKind::General), None, 0),
            series("OR", receipt, Some("receipt"), 543),
            series("PV", Some(BookKind::Payments), None, 0),
            series("QT", None, Some("quotation"), 0),
            series("RV", receipt, None, 0),
            series("TI", Some(BookKind::Sales), Some("invoice"), 0),
        ]
    );
    let mut tx = pool.begin().await?;
    let number = take(&mut tx, org, "receipt", receipt).await?;
    tx.commit().await?;
    assert_eq!(number, "OR6911-0001");
    let stays = books.set_year_offset(org, "OR".into(), 0).await;
    assert!(common::broke(&stays, Rule::SERIES_NUMBERED, Some("OR")), "{stays:?}");
    let missing = books.set_year_offset(org, "ZZ".into(), 1).await;
    assert!(common::broke(&missing, Rule::NO_SUCH_SERIES, Some("ZZ")), "{missing:?}");
    assert_eq!(audits(&pool, org).await?, before + 2);
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn books_and_series_are_set_with_approve_and_read_with_read(pool: PgPool) -> Res<()> {
    let (books, org) = books(&pool, "none").await?;
    let staff = Email::new("sam@example.com")?;
    books.add_member(org, staff, Role::Staff, None).await?;
    books.host().sign_in(person(2, "sam@example.com")?);
    assert_eq!(books.books(org).await?.items.len(), 5);
    assert_eq!(books.series(org, None).await?.items.len(), 5);
    let listed: serde_json::Value = serde_json::from_str(&books.call_tool(org, "books", &[]).await?)?;
    assert_eq!(
        listed.pointer("/0"),
        Some(&serde_json::json!({"kind": "general", "code": "JV", "order": 1, "name": "General journal"}))
    );
    let paged: serde_json::Value = serde_json::from_str(&books.call_tool(org, "series", &[]).await?)?;
    assert_eq!(
        paged.pointer("/items/0"),
        Some(&serde_json::json!({"code": "AP", "book": "purchases", "year_offset": 0, "imported": false}))
    );
    let saved = books.save_book(org, book(BookKind::General, "GJ", 1, "General")).await;
    assert!(
        matches!(saved, Err(Error::Forbidden { word: Word::Approve })),
        "{saved:?}"
    );
    let added = books
        .add_series(org, "QT".into(), "quotation".into(), None, 0, None)
        .await;
    assert!(
        matches!(added, Err(Error::Forbidden { word: Word::Approve })),
        "{added:?}"
    );
    let offset = books.set_year_offset(org, "JV".into(), 1).await;
    assert!(
        matches!(offset, Err(Error::Forbidden { word: Word::Approve })),
        "{offset:?}"
    );
    Ok(())
}

fn sales(code: &str) -> Value {
    json!({"kind": "sales", "code": code, "position": 5, "name": "Sales"})
}

fn credit_notes(year_offset: u16) -> Value {
    json!({"code": "CN", "book": "sales", "document": "credit_note", "year_offset": year_offset, "imported": false})
}

#[sqlx::test(migrations = false)]
async fn every_books_write_leaves_exactly_one_audit_row(pool: PgPool) -> Res<()> {
    let (books, org) = books(&pool, "none").await?;
    for op in common::writes("books") {
        let log = common::Log::mark(&books, org).await?;
        let (record, before, after) = match op.name() {
            "book.save" => {
                books.save_book(org, book(BookKind::Sales, "SL", 5, "Sales")).await?;
                ("book:sales", Some(sales("AR")), Some(sales("SL")))
            }
            "series.add" => {
                let (code, document) = ("CN".to_owned(), "credit_note".to_owned());
                books
                    .add_series(org, code, document, Some(BookKind::Sales), 0, None)
                    .await?;
                ("series:CN", None, Some(credit_notes(0)))
            }
            "series.offset" => {
                books.set_year_offset(org, "CN".to_owned(), 543).await?;
                ("series:CN", Some(credit_notes(0)), Some(credit_notes(543)))
            }
            other => return Err(format!("{other} has no audit case").into()),
        };
        log.one_more(&books, org, op, record, before, after).await?;
    }
    Ok(())
}
