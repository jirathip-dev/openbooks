use openbooks::testing::TestHost;
use openbooks::{Contact, Error, Journal, Line, Openbooks, Rule};
use openbooks_core::BookKind::{General, Payments, Receipts};
use openbooks_core::{BookKind, ContactKind, Date, DocumentId, DocumentState, OrgId};
use serde_json::{Value, json};
use sqlx::{PgPool, query_scalar, raw_sql};

use super::common;

use common::{Res, books, chart, ties};

type Books = Openbooks<TestHost>;

const RENT: [(&str, i64, Option<&str>); 2] = [("5000", 500, None), ("3000", -500, None)];
const RECEIPT: [(&str, i64, Option<&str>); 2] = [("1010", 600, None), ("1100", -600, Some("C1"))];

fn customer(name: &str) -> Contact {
    Contact {
        code: "C1".to_owned(),
        name: name.to_owned(),
        kind: ContactKind::Customer,
        address: None,
        email: None,
        phone: None,
        terms: None,
        currency: None,
        withholding: None,
        host_ref: None,
    }
}

async fn opened(pool: &PgPool) -> Res<(Books, OrgId)> {
    let (books, org) = books(pool, "test").await?;
    chart(&books, org).await?;
    books
        .save_value(org, 1, "P1".to_owned(), "Project one".to_owned(), true)
        .await?;
    books.require_dimension(org, "5000".to_owned(), 1, true).await?;
    let tax_id = Some("T-1".to_owned());
    books.save_contact(org, customer("Customer one"), tax_id, None).await?;
    Ok((books, org))
}

fn journal(book: BookKind, legs: &[(&str, i64, Option<&str>)]) -> Res<Journal> {
    let line = |(account, base, contact): &(&str, i64, Option<&str>)| Line {
        account: (*account).to_owned(),
        contact: contact.map(str::to_owned),
        currency: "XTS".to_owned(),
        amount: *base,
        base: *base,
        dimensions: [(*account == "5000").then(|| "P1".to_owned()), None, None],
    };
    Ok(Journal {
        book,
        date: Date::new(2026, 11, 24)?,
        memo: "Rent".to_owned(),
        contact: Some("C1".to_owned()),
        lines: legs.iter().map(line).collect(),
    })
}

async fn count(pool: &PgPool, table: &str) -> Res<i64> {
    let sql = format!("SELECT count(*) FROM ledger.{table}");
    Ok(query_scalar(&sql).fetch_one(pool).await?)
}

fn subject(id: DocumentId) -> String {
    id.get().to_string()
}

#[sqlx::test(migrations = false)]
async fn a_drafts_preview_is_leg_for_leg_the_entry_its_approval_posts_and_writes_nothing(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let rent = books.trade().journal(org, None, journal(General, &RENT)?, None).await?;
    let receipt = books
        .cash()
        .journal(org, None, journal(Receipts, &RECEIPT)?, None)
        .await?;
    let (audits, numbers) = (count(&pool, "audit").await?, count(&pool, "number").await?);
    let previews = [
        books.trade().preview(org, rent).await?,
        books.cash().preview(org, receipt).await?,
    ];
    assert_eq!(
        (count(&pool, "audit").await?, count(&pool, "number").await?),
        (audits, numbers)
    );
    let numbers = [
        books.trade().approve(org, rent).await?,
        books.cash().approve(org, receipt).await?,
    ];
    assert_eq!(numbers, ["JV2611-0001", "RV2611-0001"]);
    for (preview, number) in previews.iter().zip(&numbers) {
        let posted = books.entries().entry(org, number.clone()).await?;
        let entry = (posted.entry.book, posted.entry.date, posted.entry.memo.as_str());
        assert_eq!(entry, (preview.book, preview.date, preview.memo.as_str()));
        assert_eq!(posted.lines, preview.lines);
        assert_eq!(preview.tax, []);
    }
    let [rent, receipt] = previews;
    assert_eq!(rent.lines, journal(General, &RENT)?.lines);
    assert_eq!(receipt.lines, journal(Receipts, &RECEIPT)?.lines);
    assert_eq!(
        ties(&pool, org).await?,
        [("receivables", -600, -600), ("payables", 0, 0)]
    );
    Ok(())
}

async fn no_draft_moves(books: &Books, org: OrgId, id: DocumentId) -> Res<()> {
    let id_text = subject(id);
    let about = Some(id_text.as_str());
    let trade = books.trade();
    let tries = [
        trade
            .journal(org, Some(id), journal(General, &RENT)?, None)
            .await
            .map(drop),
        trade.approve(org, id).await.map(drop),
        trade.discard(org, id).await,
        trade.preview(org, id).await.map(drop),
    ];
    for out in &tries {
        assert!(common::broke(out, Rule::NOT_DRAFT, about), "{out:?}");
    }
    Ok(())
}

async fn not_voided(books: &Books, org: OrgId, id: DocumentId) -> Res<()> {
    let out = books.trade().void(org, id, Date::new(2026, 11, 30)?).await;
    assert!(common::broke(&out, Rule::NOT_APPROVED, Some(&subject(id))), "{out:?}");
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn each_edge_of_the_statechart_moves_a_document_and_each_other_move_is_refused(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let trade = books.trade();
    let a = trade.journal(org, None, journal(General, &RENT)?, None).await?;
    let mut changed = journal(General, &[("5000", 700, None), ("3000", -700, None)])?;
    changed.memo = "Rent, December".to_owned();
    assert_eq!(trade.journal(org, Some(a), changed.clone(), None).await?, a);
    let draft = trade.document(org, a).await?;
    assert_eq!(
        (draft.state, draft.number, draft.journal),
        (DocumentState::Draft, None, changed)
    );
    not_voided(&books, org, a).await?;
    assert_eq!(trade.approve(org, a).await?, "JV2611-0001");
    books
        .save_contact(org, customer("Renamed"), Some("T-1".to_owned()), None)
        .await?;
    let approved = trade.document(org, a).await?;
    assert_eq!(approved.state, DocumentState::Approved);
    assert_eq!(approved.party.as_deref(), Some("Customer one"));
    no_draft_moves(&books, org, a).await?;
    let reversal = trade.void(org, a, Date::new(2026, 11, 30)?).await?;
    assert_eq!(reversal, "JV2611-0002");
    let void = trade.document(org, a).await?;
    assert_eq!(
        (void.state, void.number.as_deref()),
        (DocumentState::Void, Some("JV2611-0001"))
    );
    let entry = books.entries().entry(org, "JV2611-0001".to_owned()).await?.entry;
    assert_eq!(entry.reversed_by.as_deref(), Some("JV2611-0002"));
    no_draft_moves(&books, org, a).await?;
    not_voided(&books, org, a).await?;
    let b = trade.journal(org, None, journal(General, &RENT)?, None).await?;
    trade.discard(org, b).await?;
    let discarded = trade.document(org, b).await?;
    assert_eq!((discarded.state, discarded.number), (DocumentState::Discarded, None));
    no_draft_moves(&books, org, b).await?;
    not_voided(&books, org, b).await?;
    assert_eq!(ties(&pool, org).await?, [("receivables", 0, 0), ("payables", 0, 0)]);
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_draft_the_books_refuse_neither_approves_nor_takes_a_number(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let trade = books.trade();
    let c = trade
        .journal(org, None, journal(General, &[("5000", 500, None)])?, None)
        .await?;
    let mut stranger = journal(General, &RENT)?;
    stranger.contact = Some("C9".to_owned());
    let d = trade.journal(org, None, stranger, None).await?;
    let audits = count(&pool, "audit").await?;
    for (id, rule, about) in [(c, Rule::UNBALANCED, "500"), (d, Rule::NO_SUCH_CONTACT, "C9")] {
        let preview = trade.preview(org, id).await;
        assert!(common::broke(&preview, rule, Some(about)), "{preview:?}");
        let approval = trade.approve(org, id).await;
        assert!(common::broke(&approval, rule, Some(about)), "{approval:?}");
    }
    assert_eq!(
        (count(&pool, "audit").await?, count(&pool, "number").await?),
        (audits, 0)
    );
    trade.journal(org, Some(c), journal(General, &RENT)?, None).await?;
    assert_eq!(trade.approve(org, c).await?, "JV2611-0001");
    for (book, family) in [(Receipts, "trade"), (General, "cash")] {
        let wrong = journal(book, &RECEIPT)?;
        let out = match family {
            "trade" => trade.journal(org, None, wrong, None).await,
            _ => books.cash().journal(org, None, wrong, None).await,
        };
        assert!(common::broke(&out, Rule::OTHER_FAMILY, Some(book.as_str())), "{out:?}");
    }
    assert_eq!(ties(&pool, org).await?, [("receivables", 0, 0), ("payables", 0, 0)]);
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn an_approved_documents_money_cannot_change_even_in_the_database(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let id = books
        .cash()
        .journal(org, None, journal(Receipts, &RECEIPT)?, None)
        .await?;
    books.cash().approve(org, id).await?;
    let line = format!("document {} is no draft: its lines never change", id.get());
    let document = format!("document {} is approved and never changes", id.get());
    for (sql, refused) in [
        (
            "UPDATE ledger.document_line SET amount_minor = 1, base_minor = 1",
            &line,
        ),
        (
            "INSERT INTO ledger.document_line SELECT org_id, document_id, 2, line_no, account, contact, currency, \
             amount_minor, base_minor FROM ledger.document_line",
            &line,
        ),
        ("UPDATE ledger.document SET memo = 'x'", &document),
        ("UPDATE ledger.document SET state = 'draft'", &document),
    ] {
        let out = raw_sql(sql).execute(&pool).await;
        let message = out
            .err()
            .and_then(sqlx::Error::into_database_error)
            .map(|d| d.message().to_owned());
        assert_eq!(message.as_deref(), Some(refused.as_str()), "{sql}");
    }
    let kept = books.cash().document(org, id).await?;
    assert_eq!(
        (kept.state, kept.journal),
        (DocumentState::Approved, journal(Receipts, &RECEIPT)?)
    );
    assert_eq!(
        ties(&pool, org).await?,
        [("receivables", -600, -600), ("payables", 0, 0)]
    );
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_cash_documents_id_on_a_trade_route_is_not_found_and_cash_has_no_tool(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let cash = books
        .cash()
        .journal(
            org,
            None,
            journal(Payments, &[("5000", 300, None), ("1000", -300, None)])?,
            None,
        )
        .await?;
    let id_text = subject(cash);
    let about = Some(id_text.as_str());
    let trade = books.trade();
    let day = Date::new(2026, 11, 30)?;
    let tries = [
        trade.document(org, cash).await.map(drop),
        trade.preview(org, cash).await.map(drop),
        trade
            .journal(org, Some(cash), journal(General, &RENT)?, None)
            .await
            .map(drop),
        trade.approve(org, cash).await.map(drop),
        trade.void(org, cash, day).await.map(drop),
        trade.discard(org, cash).await,
    ];
    for out in &tries {
        assert!(common::broke(out, Rule::NO_SUCH_DOCUMENT, about), "{out:?}");
    }
    let tool = books.call_tool(org, "trade_approve", &[("id", &id_text)]).await;
    assert!(common::broke(&tool, Rule::NO_SUCH_DOCUMENT, about), "{tool:?}");
    let by_hand = books.call_tool(org, "cash.approve", &[("id", &id_text)]).await;
    assert!(matches!(by_hand, Err(Error::NoSuchTool(_))), "{by_hand:?}");
    assert_eq!(books.cash().document(org, cash).await?.state, DocumentState::Draft);
    let rent = trade.journal(org, None, journal(General, &RENT)?, None).await?;
    let rent = subject(rent);
    let approved = books.call_tool(org, "trade_approve", &[("id", &rent)]).await?;
    assert_eq!(approved, "\"JV2611-0001\"");
    let voided = books
        .call_tool(org, "trade_void", &[("id", &rent), ("date", "2026-11-30")])
        .await?;
    assert_eq!(voided, "\"JV2611-0002\"");
    assert_eq!(ties(&pool, org).await?, [("receivables", 0, 0), ("payables", 0, 0)]);
    Ok(())
}

fn state(family: &str, state: &str, number: Option<&str>, book: BookKind) -> Value {
    let frozen = number.is_some();
    let leg = |account: &str, minor: i64, contact: Option<&str>| {
        let project = (account == "5000").then_some("P1");
        json!({"account": account, "contact": contact, "currency": "XTS", "amount": minor, "base": minor,
            "dimensions": [project, null, null]})
    };
    let lines = match book {
        BookKind::Receipts => json!([leg("1010", 600, None), leg("1100", -600, Some("C1"))]),
        _ => json!([leg("5000", 500, None), leg("3000", -500, None)]),
    };
    json!({
        "family": family, "kind": "journal", "state": state, "number": number, "book": book.as_str(),
        "date": "2026-11-24", "memo": "Rent", "contact": "C1", "lines": lines,
        "party": {"name": frozen.then_some("Customer one"), "tax_id": frozen.then_some("T-1")},
    })
}

async fn step(books: &Books, org: OrgId, op: &str, id: DocumentId) -> Res<(Option<Value>, Value)> {
    let (family, book, number) = match op.split(['.', '_']).next() {
        Some("trade") => ("trade", General, "JV2611-0001"),
        _ => ("cash", Receipts, "RV2611-0001"),
    };
    let day = Date::new(2026, 11, 30)?;
    let (trade, cash) = (books.trade(), books.cash());
    let draft = state(family, "draft", None, book);
    let approved = state(family, "approved", Some(number), book);
    Ok(match op {
        "trade.journal" | "cash.journal" => (None, draft),
        "trade_approve" => (Some(draft), trade.approve(org, id).await.map(|_| approved)?),
        "cash.approve" => (Some(draft), cash.approve(org, id).await.map(|_| approved)?),
        "trade_void" => (
            Some(approved),
            trade
                .void(org, id, day)
                .await
                .map(|_| state(family, "void", Some(number), book))?,
        ),
        "cash.void" => (
            Some(approved),
            cash.void(org, id, day)
                .await
                .map(|_| state(family, "void", Some(number), book))?,
        ),
        "trade.discard" => (
            Some(draft),
            trade
                .discard(org, id)
                .await
                .map(|()| state(family, "discarded", None, book))?,
        ),
        "cash.discard" => (
            Some(draft),
            cash.discard(org, id)
                .await
                .map(|()| state(family, "discarded", None, book))?,
        ),
        other => return Err(format!("{other} has no audit case").into()),
    })
}

#[sqlx::test(migrations = false)]
async fn every_documents_write_leaves_exactly_one_audit_row(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let mut last = None;
    for op in common::writes("documents") {
        let is_trade = op.name().starts_with("trade");
        let (book, legs) = if is_trade {
            (General, &RENT)
        } else {
            (Receipts, &RECEIPT)
        };
        if op.name().ends_with("discard") {
            let draft = journal(book, legs)?;
            last = Some(if is_trade {
                books.trade().journal(org, None, draft, None).await?
            } else {
                books.cash().journal(org, None, draft, None).await?
            });
        }
        let log = common::Log::mark(&books, org).await?;
        let id = if op.name().ends_with(".journal") {
            let draft = journal(book, legs)?;
            let made = if is_trade {
                books.trade().journal(org, None, draft, None).await?
            } else {
                books.cash().journal(org, None, draft, None).await?
            };
            last = Some(made);
            made
        } else {
            last.ok_or("no document yet")?
        };
        let (before, after) = step(&books, org, op.name(), id).await?;
        let record = format!("document:{}", id.get());
        log.one_more(&books, org, op, &record, before, Some(after)).await?;
    }
    assert_eq!(ties(&pool, org).await?, [("receivables", 0, 0), ("payables", 0, 0)]);
    Ok(())
}
