use openbooks::testing::TestHost;
use openbooks::{Attachment, BOOKS, Contact, Error, Holder, Journal, Line, Openbooks, Rule, Schema, Tools};
use openbooks_core::BookKind::{General, Receipts};
use openbooks_core::{BookKind, Check, ContactKind, Date, FileId, IdempotencyKey, OrgId, Refusal, Role, Tag};
use serde_json::{Value, json};
use sqlx::PgPool;

use super::common;

use common::{Res, books, chart, person, ties};

type Books = Openbooks<TestHost>;

fn customer() -> Contact {
    Contact {
        code: "C1".to_owned(),
        name: "Customer one".to_owned(),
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

fn journal(book: BookKind, legs: [(&str, i64, Option<&str>); 2]) -> Res<Journal> {
    let line = |(account, base, contact): (&str, i64, Option<&str>)| Line {
        account: account.to_owned(),
        contact: contact.map(str::to_owned),
        currency: "XTS".to_owned(),
        amount: base,
        base,
        dimensions: [None, None, None],
    };
    Ok(Journal {
        book,
        date: Date::new(2026, 11, 24)?,
        memo: "Rent".to_owned(),
        contact: Some("C1".to_owned()),
        lines: legs.into_iter().map(line).collect(),
    })
}

async fn opened(pool: &PgPool) -> Res<(Books, OrgId)> {
    let (books, org) = books(pool, "test").await?;
    chart(&books, org).await?;
    books
        .save_contact(org, customer(), Some("T-1".to_owned()), None)
        .await?;
    Ok((books, org))
}

async fn add(books: &Books, org: OrgId, holder: &Holder, name: &str, tag: Tag) -> Result<FileId, Error> {
    let bytes = format!("bytes of {name}").into_bytes();
    books
        .files()
        .add(org, holder.clone(), name.to_owned(), tag, bytes, None)
        .await
}

fn listed(id: FileId, name: &str, tag: Tag) -> Attachment {
    let size = i64::try_from(format!("bytes of {name}").len()).unwrap_or_default();
    Attachment {
        id,
        name: name.to_owned(),
        tag,
        size,
        check: Check::Unread,
    }
}

fn names(schema: &Schema) -> Vec<&'static str> {
    match schema {
        Schema::Page(inner) => names(inner),
        Schema::Object(fields) => fields.iter().map(|f| f.name).collect(),
        _ => Vec::new(),
    }
}

#[sqlx::test(migrations = false)]
async fn every_document_kind_and_record_takes_a_file_and_its_list_holds_name_tag_size_and_check_only(
    pool: PgPool,
) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let rent = journal(General, [("5000", 500, None), ("3000", -500, None)])?;
    let trade = books.trade().journal(org, None, rent, None).await?;
    let receipt = journal(Receipts, [("1010", 600, None), ("1100", -600, Some("C1"))])?;
    let cash = books.cash().journal(org, None, receipt, None).await?;
    let number = books.cash().approve(org, cash).await?;
    let holders = [
        (Holder::Document(trade), "quote.pdf", Tag::Quotation),
        (Holder::Document(cash), "slip.png", Tag::BankSlip),
        (Holder::Entry(number), "receipt.pdf", Tag::Receipt),
        (Holder::Contact("C1".to_owned()), "passport.jpg", Tag::PersonalPaper),
        (Holder::Pack("certificate:7".to_owned()), "return.pdf", Tag::FiledReturn),
    ];
    for (holder, name, tag) in &holders {
        let id = add(&books, org, holder, name, *tag).await?;
        let page = books.files().files(org, holder.clone(), None).await?;
        assert_eq!((page.items, page.next), (vec![listed(id, name, *tag)], None));
        let fetched = books.files().fetch(org, id).await?;
        assert_eq!(fetched.bytes, format!("bytes of {name}").into_bytes());
    }
    let list = BOOKS.operations().find(|op| op.name() == "files").ok_or("no list")?;
    assert_eq!(names(&list.output()), ["id", "name", "tag", "size", "check"]);
    let key = IdempotencyKey::new("file-once")?;
    let files = books.files();
    let again = || {
        let (holder, bytes) = (Holder::Document(trade), b"x".to_vec());
        files.add(org, holder, "x.pdf".to_owned(), Tag::Bill, bytes, Some(key.clone()))
    };
    assert_eq!(again().await?, again().await?);
    let page = books.files().files(org, Holder::Document(trade), None).await?;
    assert_eq!(page.items.len(), 2);
    assert_eq!(
        ties(&pool, org).await?,
        [("receivables", -600, -600), ("payables", 0, 0)]
    );
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_file_on_no_record_or_with_no_name_is_refused_and_keeps_nothing(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let missing = [
        Holder::Document(openbooks_core::DocumentId::new(999)?),
        Holder::Entry("JV2611-0001".to_owned()),
        Holder::Contact("C9".to_owned()),
        Holder::Pack(String::new()),
    ];
    for holder in &missing {
        let out = add(&books, org, holder, "a.pdf", Tag::Bill).await;
        assert!(
            common::broke(&out, Rule::NO_SUCH_HOLDER, Some(&holder.to_string())),
            "{out:?}"
        );
    }
    let contact = Holder::Contact("C1".to_owned());
    let out = add(&books, org, &contact, " ", Tag::Bill).await;
    assert!(common::broke(&out, Rule::NAMELESS_FILE, None), "{out:?}");
    assert_eq!(books.files().files(org, contact, None).await?.items, []);
    let gone = FileId::new(999)?;
    let fetched = books.files().fetch(org, gone).await;
    assert!(common::broke(&fetched, Rule::NO_SUCH_FILE, Some("999")), "{fetched:?}");
    let retagged = books.files().retag(org, gone, Tag::Bill).await;
    assert!(
        common::broke(&retagged, Rule::NO_SUCH_FILE, Some("999")),
        "{retagged:?}"
    );
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_closed_file_cannot_be_turned_into_the_readable_type_and_its_tag_decides(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let contact = Holder::Contact("C1".to_owned());
    for tag in Tag::ALL {
        let id = add(&books, org, &contact, tag.as_str(), tag).await?;
        let readable = books.files().fetch(org, id).await?.readable();
        let closed = matches!(tag, Tag::FiledReturn | Tag::PersonalPaper | Tag::Other);
        match readable {
            Ok(paper) => {
                assert!(!closed, "{tag:?} became readable");
                let bytes = format!("bytes of {}", tag.as_str()).into_bytes();
                assert_eq!((paper.tag(), paper.bytes()), (tag, bytes.as_slice()));
            }
            Err(refusal) => assert_eq!((closed, refusal), (true, Refusal::CLOSED_FILE), "{tag:?}"),
        }
    }
    let id = add(&books, org, &contact, "scan.pdf", Tag::Other).await?;
    books.files().retag(org, id, Tag::TaxInvoice).await?;
    assert_eq!(books.files().fetch(org, id).await?.readable()?.tag(), Tag::TaxInvoice);
    books.files().retag(org, id, Tag::PersonalPaper).await?;
    let out = books.files().fetch(org, id).await?.readable();
    assert_eq!(out.map(|r| r.tag()), Err(Refusal::CLOSED_FILE));
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn no_files_route_is_a_tool_so_no_tool_answers_a_files_content_path_or_link(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let id = add(&books, org, &Holder::Contact("C1".to_owned()), "bill.pdf", Tag::Bill).await?;
    let ops: Vec<_> = BOOKS
        .areas
        .iter()
        .filter(|a| a.name() == "files")
        .flat_map(openbooks::Area::operations)
        .collect();
    assert_eq!(ops.len(), 4);
    let offered = Tools::new(&[BOOKS]).offered(Role::Owner, &person(1, "ann@example.com")?);
    for op in ops {
        assert!(!op.is_tool(), "{} is a tool", op.name());
        assert!(
            !offered.iter().any(|o| o.name() == op.name()),
            "{} is offered",
            op.name()
        );
        let out = books.call_tool(org, op.name(), &[("id", &id.get().to_string())]).await;
        assert!(matches!(out, Err(Error::NoSuchTool(_))), "{out:?}");
    }
    Ok(())
}

async fn step(books: &Books, org: OrgId, op: &str, holder: &Holder) -> Res<(FileId, Option<Value>, Value)> {
    let state = |tag: &str| json!({"holder": "contact", "held": "C1", "name": "bill.pdf", "tag": tag, "size": 17, "check": "unread"});
    Ok(match op {
        "file.add" => (
            add(books, org, holder, "bill.pdf", Tag::Bill).await?,
            None,
            state("bill"),
        ),
        "file.tag" => {
            let page = books.files().files(org, holder.clone(), None).await?;
            let id = page.items.first().ok_or("no file yet")?.id;
            books.files().retag(org, id, Tag::Receipt).await?;
            (id, Some(state("bill")), state("receipt"))
        }
        other => return Err(format!("{other} has no audit case").into()),
    })
}

#[sqlx::test(migrations = false)]
async fn every_files_write_leaves_exactly_one_audit_row(pool: PgPool) -> Res<()> {
    let (books, org) = opened(&pool).await?;
    let holder = Holder::Contact("C1".to_owned());
    for op in common::writes("files") {
        let log = common::Log::mark(&books, org).await?;
        let (id, before, after) = step(&books, org, op.name(), &holder).await?;
        let record = format!("file:{}", id.get());
        log.one_more(&books, org, op, &record, before, Some(after)).await?;
    }
    assert_eq!(ties(&pool, org).await?, [("receivables", 0, 0), ("payables", 0, 0)]);
    Ok(())
}
