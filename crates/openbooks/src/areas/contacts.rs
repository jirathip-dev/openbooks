use std::sync::Arc;

use openbooks_core::{ContactKind, Currency, Email, Field, OrgId, Party, Refusal, Schema, Shape, Word};
use openbooks_db::contacts;
pub use openbooks_db::contacts::{Contact, Identity};
use sqlx::PgConnection;

use crate::kernel::{PAGE, Packs, pack_of, paged};
use crate::openapi::{Json, map, maybe, text};
use crate::tools::rows;
use crate::{Area, Ask, Error, Host, Kind, Openbooks, Operation, Page, Reply, Rule, Work};

pub(super) const AREA: Area = Area::of(&[CONTACTS, SAVE_CONTACT, SYNC_CONTACT, IDENTITY, SET_BANK]).serve(serve);

impl Rule {
    pub const NO_SUCH_TERMS: Self = Self::new("the company has no payment terms {}");
    pub const NO_SUCH_CONTACT: Self = Self::new("the company has no contact {}");
    pub const EMPLOYEE_HOLDS_ONLY_REACH: Self = Self::new(
        "an employee holds a name and how to reach them: no terms, currency, withholding, tax identity or bank account",
    );
}

const CONTACTS: Operation = crate::read!("contacts", Word::Read, "Lists the customers, suppliers and employees by code, a page at a time.", {
    after: Option<String> = "The cursor from the last page's next; absent for the first page.",
} -> Page<Contact>);

const SAVE_CONTACT: Operation = Operation::declared(
    Kind::Closed,
    "contact.save",
    Word::Draft,
    "Adds a contact, or changes the one with its code; the company's pack checks a customer or supplier.",
    contact_fields,
    <()>::schema,
);

const SYNC_CONTACT: Operation = Operation::declared(
    Kind::Closed,
    "contact.sync",
    Word::Draft,
    "Keeps a contact in step with the host's own record, by its reference; the company's pack checks a customer or supplier.",
    || {
        let host_ref = field("host_ref", "The host's reference for the contact.", String::schema());
        [vec![host_ref], contact_fields()].concat()
    },
    <()>::schema,
);

fn contact_fields() -> Vec<Field> {
    let text = Option::<String>::schema;
    vec![
        field("code", "The contact's code, unique in the company.", String::schema()),
        field("name", "Its name.", String::schema()),
        field(
            "kind",
            "Customer, supplier, both, or employee, who holds only a name and how to reach them.",
            ContactKind::schema(),
        ),
        field("address", "Its address.", text()),
        field("email", "Its email address.", Option::<Email>::schema()),
        field("phone", "Its phone number.", text()),
        field(
            "terms",
            "The code of the payment terms its documents default to.",
            text(),
        ),
        field("currency", "The currency its documents default to, by code.", text()),
        field(
            "withholding",
            "The code of the tax its settlements withhold by default.",
            text(),
        ),
        field("tax_id", "Its tax id, as plain text.", text()),
        field("branch", "Its branch, as plain text.", text()),
    ]
}

const IDENTITY: Operation = crate::closed_read!("contact.identity", Word::Draft, "Shows a person a contact's tax id, branch and bank account.", {
    code: String = "The contact's code.",
} -> Identity);

const SET_BANK: Operation = crate::closed!("contact.bank", Word::Approve, "Sets the bank account a customer or supplier is paid to; an employee has none.", {
    code: String = "The contact's code.",
    bank_account: Option<String> = "The bank account; absent to clear it.",
} -> ());

fn field(name: &'static str, about: &'static str, schema: Schema) -> Field {
    Field { name, about, schema }
}

fn json(c: &Contact) -> Json {
    let email = c.email.as_ref().map(|e| e.as_str().to_owned());
    let optional = [
        ("address", &c.address),
        ("email", &email),
        ("phone", &c.phone),
        ("terms", &c.terms),
        ("currency", &c.currency),
        ("withholding", &c.withholding),
        ("host_ref", &c.host_ref),
    ];
    let json = map([
        ("code", text(&c.code)),
        ("name", text(&c.name)),
        ("kind", text(c.kind.as_str())),
    ]);
    optional
        .into_iter()
        .fold(json, |json, (key, value)| maybe(json, key, value.as_ref()))
}

fn serve(ask: Ask<'_>) -> Work<'_, Reply> {
    Box::pin(answer(ask))
}

async fn answer(ask: Ask<'_>) -> Result<Reply, Error> {
    let (n, after, org) = (i64::from(ask.rows()), ask.after()?, ask.org);
    match ask.tool {
        "contacts" => Ok(rows(
            &contacts::contacts(ask.db, org, after.as_deref(), n).await?,
            json,
            |c| c.code.clone(),
        )),
        other => Err(Error::NoSuchTool(other.to_owned())),
    }
}

async fn check(
    packs: &Packs,
    db: &mut PgConnection,
    org: OrgId,
    contact: &Contact,
    tax_id: Option<&String>,
    branch: Option<&String>,
) -> Result<(), Error> {
    let by = contact.host_ref.as_deref().unwrap_or(&contact.code);
    let stored = contacts::contact_by(db, org, by, contact.host_ref.is_some()).await?;
    if contact.kind == ContactKind::Employee {
        let banked = stored.is_some_and(|(_, identity)| identity.bank_account.is_some());
        let trade = [&contact.terms, &contact.currency, &contact.withholding];
        if banked || tax_id.or(branch).is_some() || trade.iter().any(|f| f.is_some()) {
            return Err(Rule::EMPLOYEE_HOLDS_ONLY_REACH.broken());
        }
        return Ok(());
    }
    if let Some(code) = &contact.terms
        && !contacts::terms_exist(db, org, code).await?
    {
        return Err(Rule::NO_SUCH_TERMS.broken_by(code));
    }
    let tax = pack_of(packs, db, org).await?;
    let tax = tax.tax();
    if let Some(code) = &contact.withholding
        && !tax.withheld().iter().any(|w| w.code == code)
    {
        return Err(Refusal::UNKNOWN_TAX_CODE.into());
    }
    let party = Party {
        name: contact.name.clone(),
        tax_id: tax_id.cloned(),
    };
    Ok(tax.check_party(&party)?)
}

impl<H: Host + 'static> Openbooks<H> {
    /// One page of the contacts by code, from just after the cursor `after`; it holds no tax identity or bank account.
    pub async fn contacts(&self, org: OrgId, after: Option<String>) -> Result<Page<Contact>, Error> {
        self.read(org, CONTACTS, move |db| {
            Box::pin(async move {
                let items = contacts::contacts(db, org, after.as_deref(), i64::from(PAGE) + 1).await?;
                Ok(paged(items, |c| c.code.clone()))
            })
        })
        .await
    }

    /// Adds the contact with its tax id and branch, or changes the one with its code, once the pack passes it.
    pub async fn save_contact(
        &self,
        org: OrgId,
        contact: Contact,
        tax_id: Option<String>,
        branch: Option<String>,
    ) -> Result<(), Error> {
        let record = contacts::contact_record(&contact.code);
        let contact = Contact {
            host_ref: None,
            ..contact
        };
        self.put(org, SAVE_CONTACT, record, contact, tax_id, branch).await
    }

    /// Keeps the contact with the host's reference in step with the host's own record, once the pack passes it.
    pub async fn sync_contact(
        &self,
        org: OrgId,
        host_ref: String,
        contact: Contact,
        tax_id: Option<String>,
        branch: Option<String>,
    ) -> Result<(), Error> {
        let record = contacts::synced_contact_record(&host_ref);
        let contact = Contact {
            host_ref: Some(host_ref),
            ..contact
        };
        self.put(org, SYNC_CONTACT, record, contact, tax_id, branch).await
    }

    async fn put(
        &self,
        org: OrgId,
        op: Operation,
        record: openbooks_db::audit::Record,
        contact: Contact,
        tax_id: Option<String>,
        branch: Option<String>,
    ) -> Result<(), Error> {
        if let Some(code) = &contact.currency {
            Currency::new(code, 0)?;
        }
        let packs = Arc::clone(&self.packs);
        let host_ref = contact
            .host_ref
            .as_deref()
            .map_or_else(String::new, |r| format!("{r} "));
        let detail = format!("{host_ref}{} {} {}", contact.code, contact.kind.as_str(), contact.name);
        self.write(org, op, record, detail, None, move |db| {
            Box::pin(async move {
                check(&packs, db, org, &contact, tax_id.as_ref(), branch.as_ref()).await?;
                Ok(contacts::save(db, org, &contact, tax_id.as_deref(), branch.as_deref()).await?)
            })
        })
        .await
    }

    /// The contact's tax id, branch and bank account, for a person to see.
    pub async fn contact_identity(&self, org: OrgId, code: String) -> Result<Identity, Error> {
        self.read(org, IDENTITY, move |db| {
            Box::pin(async move {
                let found = contacts::contact_by(db, org, &code, false).await?;
                found
                    .map(|(_, identity)| identity)
                    .ok_or_else(|| Rule::NO_SUCH_CONTACT.broken_by(code))
            })
        })
        .await
    }

    /// Sets or clears the bank account the customer or supplier with the code is paid to.
    pub async fn set_bank_account(&self, org: OrgId, code: String, bank_account: Option<String>) -> Result<(), Error> {
        let detail = format!("{code} {}", if bank_account.is_some() { "set" } else { "cleared" });
        let record = contacts::contact_record(&code);
        self.write(org, SET_BANK, record, detail, None, move |db| {
            Box::pin(async move {
                let found = contacts::contact_by(db, org, &code, false).await?;
                match found {
                    None => Err(Rule::NO_SUCH_CONTACT.broken_by(code)),
                    Some((contact, _)) if contact.kind == ContactKind::Employee => {
                        Err(Rule::EMPLOYEE_HOLDS_ONLY_REACH.broken())
                    }
                    Some(_) => Ok(contacts::set_bank(db, org, &code, bank_account.as_deref())
                        .await
                        .map(drop)?),
                }
            })
        })
        .await
    }
}
