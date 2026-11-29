use openbooks::testing::TestHost;
use openbooks::{Account, Book, DimensionValue, Item, Openbooks, Operation, Terms, Unit};
use openbooks_core::{AccountType, BookKind, Date, Email, ItemKind, OrgId, Role};
use serde_json::{Value, json};

use crate::Res;

fn wes(role: &str, removed: bool) -> Value {
    json!({"email": "wes@example.com", "user_id": null, "role": role, "removed": removed})
}

type Seen = (String, Option<Value>, Option<Value>);

pub async fn call(books: &Openbooks<TestHost>, org: OrgId, op: &Operation) -> Res<Seen> {
    let address = Email::new("wes@example.com")?;
    let record = "member:wes@example.com".to_owned();
    match op.name() {
        "member.add" => books.add_member(org, address, Role::Staff, None).await?,
        "member.role" => books.change_role(org, address, Role::Viewer).await?,
        "member.remove" => books.remove_member(org, address).await?,
        _ => return set_up(books, org, op).await,
    }
    Ok(match op.name() {
        "member.add" => (record, None, Some(wes("staff", false))),
        "member.role" => (record, Some(wes("staff", false)), Some(wes("viewer", false))),
        _ => (record, Some(wes("viewer", false)), Some(wes("viewer", true))),
    })
}

fn cash(requires: &Value) -> Value {
    json!({"code": "1000", "name": "Cash", "type": "asset", "parent_id": null, "active": true, "currency": null, "requires": requires})
}

fn kinds(names: &[&str]) -> Value {
    Value::Array(
        (1..)
            .zip(names)
            .map(|(slot, name)| json!({"slot": slot, "name": name}))
            .collect(),
    )
}

fn value(code: &str, name: &str, host_ref: &Value) -> Value {
    json!({"code": code, "name": name, "active": true, "host_ref": host_ref})
}

async fn set_up(books: &Openbooks<TestHost>, org: OrgId, op: &Operation) -> Res<Seen> {
    let text = str::to_owned;
    let day = Date::new(2026, 1, 1)?;
    let (record, before, after) = match op.name() {
        "account.save" => {
            let cash_account = Account {
                code: text("1000"),
                name: text("Cash"),
                account_type: AccountType::Asset,
                parent: None,
                active: true,
                currency: None,
            };
            books.save_account(org, cash_account).await?;
            ("account:1000", None, Some(cash(&Value::Null)))
        }
        "account.require" => {
            books.require_dimension(org, text("1000"), 1, true).await?;
            ("account:1000", Some(cash(&Value::Null)), Some(cash(&json!([1]))))
        }
        "account.role" => {
            books.give_role(org, text("receivables"), day, text("1000")).await?;
            (
                "role:receivables",
                None,
                Some(json!([{"from": "2026-01-01", "account": "1000"}])),
            )
        }
        _ => return dimensions(books, org, op).await,
    };
    Ok((record.to_owned(), before, after))
}

async fn dimensions(books: &Openbooks<TestHost>, org: OrgId, op: &Operation) -> Res<Seen> {
    let text = str::to_owned;
    let (record, before, after) = match op.name() {
        "dimension.add" => {
            books.add_dimension(org, text("Cost centre"), None).await?;
            (
                "dimensions",
                Some(kinds(&["Project"])),
                Some(kinds(&["Project", "Cost centre"])),
            )
        }
        "dimension.rename" => {
            books.rename_dimension(org, 2, text("Department")).await?;
            (
                "dimensions",
                Some(kinds(&["Project", "Cost centre"])),
                Some(kinds(&["Project", "Department"])),
            )
        }
        "dimension.remove" => {
            books.remove_dimension(org, 2).await?;
            (
                "dimensions",
                Some(kinds(&["Project", "Department"])),
                Some(kinds(&["Project"])),
            )
        }
        "dimension_value.save" => {
            books.save_value(org, 1, text("P1"), text("Bridge"), true).await?;
            ("value:1:P1", None, Some(value("P1", "Bridge", &Value::Null)))
        }
        "dimension_value.sync" => {
            let synced = DimensionValue {
                code: text("P7"),
                name: text("Tunnel"),
                active: true,
                host_ref: None,
            };
            books.sync_value(org, 1, text("job-7"), synced).await?;
            ("value:1:host:job-7", None, Some(value("P7", "Tunnel", &json!("job-7"))))
        }
        "terms.save" => {
            let net = Terms {
                code: text("NET"),
                name: text("Net"),
                days: 30,
                active: true,
            };
            books.save_terms(org, net).await?;
            (
                "terms:NET",
                None,
                Some(json!({"code": "NET", "name": "Net", "days": 30, "active": true})),
            )
        }
        _ => return catalogue(books, org, op).await,
    };
    Ok((record.to_owned(), before, after))
}

async fn catalogue(books: &Openbooks<TestHost>, org: OrgId, op: &Operation) -> Res<Seen> {
    let text = str::to_owned;
    let (record, before, after) = match op.name() {
        "unit.save" => {
            let unit = Unit {
                code: text("EA"),
                name: text("Each"),
            };
            books.save_unit(org, unit).await?;
            ("unit:EA", None, Some(json!({"code": "EA", "name": "Each"})))
        }
        "item.save" => {
            books.save_item(org, widget("W1")).await?;
            ("item:W1", None, Some(item_json("W1", &Value::Null)))
        }
        "item.sync" => {
            books.sync_item(org, text("sku-9"), widget("W9")).await?;
            ("item:host:sku-9", None, Some(item_json("W9", &json!("sku-9"))))
        }
        _ => return numbering(books, org, op).await,
    };
    Ok((record.to_owned(), before, after))
}

fn sales(code: &str) -> Value {
    json!({"kind": "sales", "code": code, "position": 5, "name": "Sales"})
}

fn credit_notes(year_offset: u16) -> Value {
    json!({"code": "CN", "book": "sales", "document": "credit_note", "year_offset": year_offset})
}

async fn numbering(books: &Openbooks<TestHost>, org: OrgId, op: &Operation) -> Res<Seen> {
    let text = str::to_owned;
    let (record, before, after) = match op.name() {
        "book.save" => {
            let renamed = Book {
                kind: BookKind::Sales,
                code: text("SL"),
                order: 5,
                name: text("Sales"),
            };
            books.save_book(org, renamed).await?;
            ("book:sales", Some(sales("AR")), Some(sales("SL")))
        }
        "series.add" => {
            let (code, document) = (text("CN"), text("credit_note"));
            books
                .add_series(org, code, document, Some(BookKind::Sales), 0, None)
                .await?;
            ("series:CN", None, Some(credit_notes(0)))
        }
        "series.offset" => {
            books.set_year_offset(org, text("CN"), 543).await?;
            ("series:CN", Some(credit_notes(0)), Some(credit_notes(543)))
        }
        other => return Err(format!("{other} is a declared write this walk does not call").into()),
    };
    Ok((record.to_owned(), before, after))
}

fn widget(code: &str) -> Item {
    Item {
        code: code.to_owned(),
        name: format!("Widget {code}"),
        kind: ItemKind::Stock,
        unit: "EA".to_owned(),
        sales_account: None,
        purchase_account: None,
        sales_tax: None,
        purchase_tax: None,
        weight: None,
        volume: None,
        host_ref: None,
    }
}

fn item_json(code: &str, host_ref: &Value) -> Value {
    json!({
        "code": code, "name": format!("Widget {code}"), "kind": "stock", "sales_tax": null, "purchase_tax": null,
        "weight_e4": null, "volume_e4": null, "host_ref": host_ref,
    })
}

pub fn without_ids(snapshot: Option<Value>) -> Option<Value> {
    snapshot.map(|mut snapshot| {
        if let Some(fields) = snapshot.as_object_mut() {
            fields.retain(|key, _| !key.ends_with("_id") || key == "parent_id" || key == "user_id");
        }
        snapshot
    })
}
