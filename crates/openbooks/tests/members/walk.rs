use openbooks::testing::TestHost;
use openbooks::{Contact, Openbooks, Operation};
use openbooks_core::{ContactKind, OrgId};
use serde_json::{Value, json};

use super::{Res, Seen};

fn contact(code: &str, host_ref: &Value, bank_account: &Value) -> Value {
    json!({"code": code, "name": "Ann Co", "kind": "customer", "address": null, "email": null, "phone": null,
        "currency": null, "withholding": null, "tax_id": null, "branch": null, "bank_account": bank_account, "host_ref": host_ref})
}

pub(super) async fn contacts(books: &Openbooks<TestHost>, org: OrgId, op: &Operation) -> Res<Seen> {
    let ann = |code: &str| Contact {
        code: code.to_owned(),
        name: "Ann Co".to_owned(),
        kind: ContactKind::Customer,
        address: None,
        email: None,
        phone: None,
        terms: None,
        currency: None,
        withholding: None,
        host_ref: None,
    };
    let (record, before, after) = match op.name() {
        "contact.save" => {
            books.save_contact(org, ann("C1"), None, None).await?;
            ("contact:C1", None, Some(contact("C1", &Value::Null, &Value::Null)))
        }
        "contact.sync" => {
            books
                .sync_contact(org, "crm-7".to_owned(), ann("C7"), None, None)
                .await?;
            (
                "contact:host:crm-7",
                None,
                Some(contact("C7", &json!("crm-7"), &Value::Null)),
            )
        }
        "contact.bank" => {
            books
                .set_bank_account(org, "C1".to_owned(), Some("123-4".to_owned()))
                .await?;
            (
                "contact:C1",
                Some(contact("C1", &Value::Null, &Value::Null)),
                Some(contact("C1", &Value::Null, &json!("123-4"))),
            )
        }
        other => return Err(format!("{other} is a declared write this walk does not call").into()),
    };
    Ok((record.to_owned(), before, after))
}
