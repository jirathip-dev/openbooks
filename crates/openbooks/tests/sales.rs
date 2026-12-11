use openbooks::testing::TestHost;
use openbooks::{Account, Contact, Error, Journal, Line, Openbooks, Rule, Sale, SaleLine, TaxAmount};
use openbooks_core::{AccountType, BookKind, ContactKind, Date, DocumentId, DocumentState, OrgId, Refusal, SaleKind};
use serde_json::{Value, json};
use sqlx::{PgPool, query_scalar};

use super::common;

use common::{Res, books, chart, ties};

type Books = Openbooks<TestHost>;

fn customer(code: &str) -> (Contact, Option<String>) {
    let contact = Contact {
        code: code.to_owned(),
        name: format!("Customer {code}"),
        kind: ContactKind::Customer,
        address: None,
        email: None,
        phone: None,
        terms: None,
        currency: None,
        withholding: None,
        host_ref: None,
    };
    (contact, Some(format!("T-{code}")))
}

async fn opened(pool: &PgPool) -> Res<(Books, OrgId)> {
    let (books, org) = books(pool, "test").await?;
    chart(&books, org).await?;
    let undue = Account {
        code: "2101".to_owned(),
        name: "Added tax undue".to_owned(),
        account_type: AccountType::Liability,
        parent: None,
        active: true,
        currency: None,
    };
    books.save_account(org, undue).await?;
    let from = Date::new(2026, 1, 1)?;
    books
        .give_role(org, "added_tax_undue".to_owned(), from, "2101".to_owned())
        .await?;
    for code in ["C1", "C2"] {
        let (contact, tax_id) = customer(code);
        books.save_contact(org, contact, tax_id, None).await?;
    }
    Ok((books, org))
}

fn sale(contact: &str, lines: &[(i64, bool)]) -> Res<Sale> {
    let line = |(amount, taxed): &(i64, bool)| SaleLine {
        account: "4000".to_owned(),
        amount: *amount,
        codes: if *taxed { vec!["T7".to_owned()] } else { Vec::new() },
        dimensions: [None, None, None],
    };
    Ok(Sale {
        date: Date::new(2026, 11, 24)?,
        memo: "Goods".to_owned(),
        contact: contact.to_owned(),
        lines: lines.iter().map(line).collect(),
    })
}

fn legs(table: &[(&str, i64)]) -> Vec<Line> {
    let leg = |(account, base): &(&str, i64)| Line {
        account: (*account).to_owned(),
        contact: (*account == "1100").then(|| "C1".to_owned()),
        currency: "XTS".to_owned(),
        amount: *base,
        base: *base,
        dimensions: [None, None, None],
    };
    table.iter().map(leg).collect()
}

fn t7(taxable: i64, tax: i64) -> Vec<TaxAmount> {
    vec![TaxAmount {
        code: "T7".to_owned(),
        taxable,
        tax,
    }]
}

async fn count(pool: &PgPool, table: &str) -> Res<i64> {
    let sql = format!("SELECT count(*) FROM ledger.{table}");
    Ok(query_scalar(&sql).fetch_one(pool).await?)
}

async fn approved(books: &Books, org: OrgId, id: DocumentId, number: &str, table: &[(&str, i64)]) -> Res<()> {
    let preview = books.sales().preview(org, id).await?;
    assert_eq!(books.sales().approve(org, id).await?, number);
    let posted = books.entries().entry(org, number.to_owned()).await?;
    assert_eq!(
        (posted.entry.book, posted.entry.memo.as_str()),
        (BookKind::Sales, "Goods")
    );
    assert_eq!(posted.lines, legs(table), "{number}");
    assert_eq!(preview.lines, posted.lines, "{number}");
    let [(_, control, sub), _] = ties(books.host().pool(), org).await?;
    assert_eq!(control, sub, "{number}");
    Ok(())
}

type Note = (SaleKind, bool, (i64, bool), &'static str, [(&'static str, i64); 3]);

const NOTES: [Note; 4] = [
    (
        SaleKind::CreditNote,
        true,
        (200, true),
        "AR2611-0001",
        [("1100", -214), ("4000", 200), ("2101", 14)],
    ),
    (
        SaleKind::DebitNote,
        true,
        (100, true),
        "AR2611-0002",
        [("1100", 107), ("4000", -100), ("2101", -7)],
    ),
    (
        SaleKind::CreditNote,
        false,
        (300, true),
        "AR2611-0003",
        [("1100", -321), ("4000", 300), ("2101", 21)],
    ),
    (
        SaleKind::DebitNote,
        false,
        (400, true),
        "AR2611-0004",
        [("1100", 428), ("4000", -400), ("2101", -28)],
    ),
];

#[sqlx::test(migrations = false)]
async fn each_kinds_posting_matches_its_table_under_the_test_pack(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let sales = books.sales();
    let invoice = sales
        .invoice(org, None, sale("C1", &[(1000, true), (500, false)])?, None)
        .await?;
    let preview = sales.preview(org, invoice).await?;
    assert_eq!((preview.book, preview.tax), (BookKind::Sales, t7(1000, 70)));
    let table = [("1100", 1570), ("4000", -1000), ("4000", -500), ("2101", -70)];
    approved(&books, org, invoice, "TI2611-0001", &table).await?;
    for (kind, refers, line, number, table) in NOTES {
        let reference = refers.then_some(invoice);
        let note = sale("C1", &[line])?;
        let id = match kind {
            SaleKind::CreditNote => sales.credit_note(org, None, reference, note, None).await?,
            _ => sales.debit_note(org, None, reference, note, None).await?,
        };
        let draft = sales.document(org, id).await?;
        assert_eq!((draft.kind, draft.reference), (kind, reference));
        approved(&books, org, id, number, &table).await?;
    }
    let owed = 1570 - 214 + 107 - 321 + 428;
    assert_eq!(
        ties(&pool, org).await?,
        [("receivables", owed, owed), ("payables", 0, 0)]
    );
    let plain = sales.invoice(org, None, sale("C1", &[(250, false)])?, None).await?;
    assert_eq!(sales.preview(org, plain).await?.tax, []);
    approved(&books, org, plain, "TI2611-0002", &[("1100", 250), ("4000", -250)]).await?;
    let owed = owed + 250;
    assert_eq!(
        ties(&pool, org).await?,
        [("receivables", owed, owed), ("payables", 0, 0)]
    );
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_credit_note_cannot_exceed_what_is_open_on_its_invoice(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let sales = books.sales();
    let invoice = sales.invoice(org, None, sale("C1", &[(1000, true)])?, None).await?;
    sales.approve(org, invoice).await?;
    let over = sales
        .credit_note(org, None, Some(invoice), sale("C1", &[(1001, true)])?, None)
        .await?;
    let (audits, numbers) = (count(&pool, "audit").await?, count(&pool, "number").await?);
    let preview = sales.preview(org, over).await;
    assert!(common::broke(&preview, Rule::OVER_OPEN, Some("1070")), "{preview:?}");
    let refused = sales.approve(org, over).await;
    assert!(common::broke(&refused, Rule::OVER_OPEN, Some("1070")), "{refused:?}");
    assert_eq!(
        (count(&pool, "audit").await?, count(&pool, "number").await?),
        (audits, numbers)
    );
    let part = sales
        .credit_note(org, None, Some(invoice), sale("C1", &[(600, true)])?, None)
        .await?;
    sales.approve(org, part).await?;
    let refused = sales.approve(org, over).await;
    assert!(common::broke(&refused, Rule::OVER_OPEN, Some("428")), "{refused:?}");
    let debit = sales
        .debit_note(org, None, Some(invoice), sale("C1", &[(601, true)])?, None)
        .await?;
    sales.approve(org, debit).await?;
    assert_eq!(sales.approve(org, over).await?, "AR2611-0003");
    let after = sales
        .credit_note(org, None, Some(invoice), sale("C1", &[(1, false)])?, None)
        .await?;
    let refused = sales.approve(org, after).await;
    assert!(common::broke(&refused, Rule::OVER_OPEN, Some("0")), "{refused:?}");
    let day = Date::new(2026, 11, 30)?;
    let voided = sales.void(org, invoice, day).await;
    assert!(
        common::broke(&voided, Rule::NOTES_STAND, Some(&invoice.get().to_string())),
        "{voided:?}"
    );
    sales.void(org, part, day).await?;
    assert_eq!(sales.approve(org, after).await?, "AR2611-0005");
    assert_eq!(sales.document(org, part).await?.state, DocumentState::Void);
    let owed = 1070 + 643 - 1071 - 1;
    assert_eq!(
        ties(&pool, org).await?,
        [("receivables", owed, owed), ("payables", 0, 0)]
    );
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_note_refers_only_to_an_approved_invoice_to_its_customer(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let sales = books.sales();
    let draft = sales.invoice(org, None, sale("C1", &[(100, false)])?, None).await?;
    let other = sales.invoice(org, None, sale("C2", &[(100, false)])?, None).await?;
    sales.approve(org, other).await?;
    let note = sales
        .credit_note(org, None, None, sale("C1", &[(10, false)])?, None)
        .await?;
    sales.approve(org, note).await?;
    let journal = Journal {
        book: BookKind::General,
        date: Date::new(2026, 11, 24)?,
        memo: "Rent".to_owned(),
        contact: None,
        lines: Vec::new(),
    };
    let rent = books.trade().journal(org, None, journal, None).await?;
    let audits = count(&pool, "audit").await?;
    for reference in [draft, other, note, rent] {
        let about = reference.get().to_string();
        let out = sales
            .credit_note(org, None, Some(reference), sale("C1", &[(10, false)])?, None)
            .await;
        assert!(common::broke(&out, Rule::NOT_AN_OPEN_INVOICE, Some(&about)), "{out:?}");
        let out = sales
            .debit_note(org, None, Some(reference), sale("C1", &[(10, false)])?, None)
            .await;
        assert!(common::broke(&out, Rule::NOT_AN_OPEN_INVOICE, Some(&about)), "{out:?}");
    }
    assert_eq!(count(&pool, "audit").await?, audits);
    let about = rent.get().to_string();
    let out = sales.document(org, rent).await;
    assert!(common::broke(&out, Rule::NO_SUCH_DOCUMENT, Some(&about)), "{out:?}");
    let about = draft.get().to_string();
    let out = books.trade().document(org, draft).await;
    assert!(common::broke(&out, Rule::NO_SUCH_DOCUMENT, Some(&about)), "{out:?}");
    let out = books.call_tool(org, "trade_approve", &[("id", &about)]).await;
    assert!(common::broke(&out, Rule::NO_SUCH_DOCUMENT, Some(&about)), "{out:?}");
    let out = sales
        .credit_note(org, Some(draft), None, sale("C1", &[(10, false)])?, None)
        .await;
    assert!(common::broke(&out, Rule::NO_SUCH_DOCUMENT, Some(&about)), "{out:?}");
    assert_eq!(ties(&pool, org).await?, [("receivables", 90, 90), ("payables", 0, 0)]);
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_sales_draft_the_pack_or_the_books_refuse_neither_approves_nor_takes_a_number(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let sales = books.sales();
    let stranger = sales.invoice(org, None, sale("C9", &[(100, false)])?, None).await?;
    let zero = sales
        .invoice(org, None, sale("C1", &[(100, false), (0, false)])?, None)
        .await?;
    let mut unknown = sale("C1", &[(100, false)])?;
    unknown.lines.iter_mut().for_each(|l| l.codes = vec!["X9".to_owned()]);
    let unknown = sales.invoice(org, None, unknown, None).await?;
    let (audits, numbers) = (count(&pool, "audit").await?, count(&pool, "number").await?);
    for (id, rule, about) in [
        (stranger, Rule::NO_SUCH_CONTACT, "C9"),
        (zero, Rule::LINE_NOT_ABOVE_ZERO, "0"),
    ] {
        let out = sales.preview(org, id).await;
        assert!(common::broke(&out, rule, Some(about)), "{out:?}");
        let out = sales.approve(org, id).await;
        assert!(common::broke(&out, rule, Some(about)), "{out:?}");
    }
    let out = sales.approve(org, unknown).await;
    assert!(matches!(out, Err(Error::Refused(Refusal::UNKNOWN_TAX_CODE))), "{out:?}");
    assert_eq!(
        (count(&pool, "audit").await?, count(&pool, "number").await?),
        (audits, numbers)
    );
    sales
        .invoice(org, Some(zero), sale("C1", &[(100, false)])?, None)
        .await?;
    let id_text = zero.get().to_string();
    let approved = books.call_tool(org, "sales_approve", &[("id", &id_text)]).await?;
    assert_eq!(approved, "\"TI2611-0001\"");
    let out = sales.invoice(org, Some(zero), sale("C1", &[(5, false)])?, None).await;
    assert!(common::broke(&out, Rule::NOT_DRAFT, Some(&id_text)), "{out:?}");
    let out = sales.discard(org, zero).await;
    assert!(common::broke(&out, Rule::NOT_DRAFT, Some(&id_text)), "{out:?}");
    let voided = books
        .call_tool(org, "sales_void", &[("id", &id_text), ("date", "2026-11-30")])
        .await?;
    assert_eq!(voided, "\"AR2611-0001\"");
    let void = sales.document(org, zero).await?;
    assert_eq!(
        (void.state, void.number.as_deref()),
        (DocumentState::Void, Some("TI2611-0001"))
    );
    let out = sales.void(org, zero, Date::new(2026, 11, 30)?).await;
    assert!(common::broke(&out, Rule::NOT_APPROVED, Some(&id_text)), "{out:?}");
    assert_eq!(ties(&pool, org).await?, [("receivables", 0, 0), ("payables", 0, 0)]);
    Ok(())
}

fn state(kind: &str, state: &str, number: Option<&str>) -> Value {
    let frozen = number.is_some();
    json!({
        "family": "trade", "kind": kind, "state": state, "number": number, "book": "sales",
        "date": "2026-11-24", "memo": "Goods", "contact": "C1", "reference": null,
        "party": {"name": frozen.then_some("Customer C1"), "tax_id": frozen.then_some("T-C1")},
        "lines": [{"account": "4000", "amount": 100, "codes": ["T7"], "dimensions": [null, null, null]}],
    })
}

async fn step(books: &Books, org: OrgId, op: &str, id: DocumentId) -> Res<(Option<Value>, Value)> {
    let sales = books.sales();
    let draft = |kind| state(kind, "draft", None);
    Ok(match op {
        "sales.invoice" => (None, draft("invoice")),
        "sales.credit_note" => (None, draft("credit_note")),
        "sales.debit_note" => (None, draft("debit_note")),
        "sales_approve" => {
            sales.approve(org, id).await?;
            (
                Some(draft("debit_note")),
                state("debit_note", "approved", Some("AR2611-0001")),
            )
        }
        "sales_void" => {
            sales.void(org, id, Date::new(2026, 11, 30)?).await?;
            let approved = state("debit_note", "approved", Some("AR2611-0001"));
            (Some(approved), state("debit_note", "void", Some("AR2611-0001")))
        }
        "sales.discard" => {
            sales.discard(org, id).await?;
            (Some(draft("invoice")), state("invoice", "discarded", None))
        }
        other => return Err(format!("{other} has no audit case").into()),
    })
}

#[sqlx::test(migrations = false)]
async fn every_sales_write_leaves_exactly_one_audit_row(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let sales = books.sales();
    let mut last = None;
    for op in common::writes("sales") {
        let name = op.name();
        if name == "sales.discard" {
            last = Some(sales.invoice(org, None, sale("C1", &[(100, true)])?, None).await?);
        }
        let log = common::Log::mark(&books, org).await?;
        let id = match name {
            "sales.invoice" => sales.invoice(org, None, sale("C1", &[(100, true)])?, None).await?,
            "sales.credit_note" => {
                sales
                    .credit_note(org, None, None, sale("C1", &[(100, true)])?, None)
                    .await?
            }
            "sales.debit_note" => {
                sales
                    .debit_note(org, None, None, sale("C1", &[(100, true)])?, None)
                    .await?
            }
            _ => last.ok_or("no document yet")?,
        };
        last = Some(id);
        let (before, after) = step(&books, org, name, id).await?;
        log.one_more(&books, org, op, &format!("document:{}", id.get()), before, Some(after))
            .await?;
    }
    assert_eq!(ties(&pool, org).await?, [("receivables", 0, 0), ("payables", 0, 0)]);
    Ok(())
}
