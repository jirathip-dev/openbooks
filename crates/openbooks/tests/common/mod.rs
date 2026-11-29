#![allow(dead_code, reason = "each test file uses some of these")]

use openbooks::testing::{TestHost, TestPack};
use openbooks::{Account, Area, BOOKS, Error, Filter, Openbooks, Operation, Rule, SignedIn};
use openbooks_core::{AccountType, Currency, Date, Email, OrgId, UserId};
use serde_json::Value;
use sqlx::{PgPool, query_as, query_scalar};

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// An address, or the refusal it gets.
pub fn email(text: &str) -> Res<Email> {
    Ok(Email::new(text)?)
}

/// A person signed in by user id and address.
pub fn person(user: i64, address: &str) -> Res<SignedIn> {
    Ok(SignedIn::person(UserId::new(user)?, email(address)?))
}

/// A company, Acme, opened by ann@example.com under the pack named, with the test pack offered.
pub async fn books(pool: &PgPool, pack: &str) -> Res<(Openbooks<TestHost>, OrgId)> {
    let books = Openbooks::new(TestHost::new(pool.clone()))
        .pack(TestPack::default())
        .build();
    books.migrate(pool).await?;
    books.host().sign_in(person(1, "ann@example.com")?);
    let org = books
        .create_company("Acme", Currency::new("XTS", 2)?, pack, None)
        .await?;
    Ok((books, org))
}

/// A small chart: cash 1000 with child 1010, receivables 1100, payables 2100, equity 3000, income 4000, expense 5000, each role given from 2026-01-01.
pub async fn chart(books: &Openbooks<TestHost>, org: OrgId) -> Res<()> {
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
    Ok(())
}

/// Every audit row's action, in the order they were written.
pub async fn audits(pool: &PgPool) -> Res<Vec<String>> {
    let sql = "SELECT action FROM ledger.audit ORDER BY length(audit_id), audit_id";
    Ok(query_scalar(sql).fetch_all(pool).await?)
}

const CONTROL: &str = "WITH RECURSIVE down AS (SELECT account_id FROM ledger.account_role WHERE org_id = $1 AND role = $2 \
     UNION SELECT a.account_id FROM ledger.account a JOIN down ON a.org_id = $1 AND a.parent_id = down.account_id) \
     SELECT coalesce(sum(l.base_minor), 0)::bigint, coalesce(sum(l.base_minor) FILTER (WHERE e.book = ANY($3)), 0)::bigint \
     FROM ledger.line l JOIN ledger.entry e USING (org_id, entry_id) \
     WHERE l.org_id = $1 AND e.posted_at IS NOT NULL AND l.account_id IN (SELECT account_id FROM down)";

/// Fails unless each sub-ledger equals its control account: what the books of receivables and of payables posted to their control accounts, against what those accounts hold; answers the two balances.
pub async fn ties(pool: &PgPool, org: OrgId) -> Res<(i64, i64)> {
    let mut held = Vec::new();
    for (role, own) in [
        ("receivables", ["sales", "receipts"]),
        ("payables", ["purchases", "payments"]),
    ] {
        let own: Vec<String> = own.map(str::to_owned).to_vec();
        let (control, sub): (i64, i64) = query_as(CONTROL)
            .bind(org.get())
            .bind(role)
            .bind(own)
            .fetch_one(pool)
            .await?;
        assert_eq!(control, sub, "the {role} sub-ledger strays from its control account");
        held.push(control);
    }
    match *held.as_slice() {
        [receivables, payables] => Ok((receivables, payables)),
        _ => Err("two sub-ledgers".into()),
    }
}

/// Whether the outcome is the rule broken about this subject.
pub fn broke<T>(out: &Result<T, Error>, rule: Rule, subject: Option<&str>) -> bool {
    matches!(out, Err(Error::Broke { rule: broken, subject: about }) if *broken == rule && about.as_deref() == subject)
}

/// The writes an area declares, in its order.
pub fn writes(area: &str) -> Vec<&'static Operation> {
    let declared = BOOKS.areas.iter().filter(|a| a.name() == area);
    declared.flat_map(Area::operations).filter(|op| op.is_write()).collect()
}

/// A snapshot as JSON without the ids the database picks, but the parent's and the person's.
pub fn without_ids(snapshot: Option<Value>) -> Option<Value> {
    snapshot.map(|mut snapshot| {
        if let Some(fields) = snapshot.as_object_mut() {
            fields.retain(|key, _| !key.ends_with("_id") || key == "parent_id" || key == "user_id");
        }
        snapshot
    })
}

fn json(text: Option<&String>) -> Res<Option<Value>> {
    Ok(text.map(|t| serde_json::from_str(t)).transpose()?)
}

/// The company's audit log at one moment, to check what one write adds.
pub struct Log(usize);

impl Log {
    pub async fn mark(books: &Openbooks<TestHost>, org: OrgId) -> Res<Self> {
        Ok(Self(books.audit(org, Filter::default(), None).await?.items.len()))
    }

    /// Fails unless the log grew by exactly one row, for this operation, on this record, with this state before and after.
    pub async fn one_more(
        self,
        books: &Openbooks<TestHost>,
        org: OrgId,
        op: &Operation,
        record: &str,
        before: Option<Value>,
        after: Option<Value>,
    ) -> Res<()> {
        let rows = books.audit(org, Filter::default(), None).await?.items;
        let added = rows.len() - self.0;
        assert_eq!(added, 1, "{} left {added} audit rows", op.name());
        let row = rows.last().ok_or("no row")?;
        assert_eq!((row.action.as_str(), row.record.as_str()), (op.name(), record));
        let seen = (
            without_ids(json(row.before.as_ref())?),
            without_ids(json(row.after.as_ref())?),
        );
        assert_eq!(seen, (before, after), "{}", op.name());
        Ok(())
    }
}
