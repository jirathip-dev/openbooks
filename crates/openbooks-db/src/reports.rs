use openbooks_core::{AccountType, BookKind, Date, OrgId, Period, Schema, Shape};
use sqlx::{PgConnection, query_as};

use crate::entries::{bounds, day_of, field, minor};
use crate::schema::refused;

/// One account's line of the trial balance in base currency: its balance before the period, its debits and credits in it, and its balance at its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Balance {
    pub account: String,
    pub name: String,
    pub account_type: AccountType,
    pub opening: i64,
    pub debit: i64,
    pub credit: i64,
    pub closing: i64,
}

/// The trial balance for a period: each account with a posted line by its end, and the totals of each column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrialBalance {
    pub accounts: Vec<Balance>,
    pub totals: Totals,
}

/// The trial balance's column totals in base currency; opening and closing are zero when the books balance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub opening: i64,
    pub debit: i64,
    pub credit: i64,
    pub closing: i64,
}

type BalanceRow = (String, String, String, i64, i64, i64, i64);

/// Each account with a posted line dated by the period's end, by code, with its opening, movement and closing in base currency; a year's closing entry dated on the period's last day is left out.
pub async fn balances(db: &mut PgConnection, org: OrgId, period: Period) -> Result<Vec<Balance>, sqlx::Error> {
    let (from, to) = bounds(period);
    let rows: Vec<BalanceRow> = query_as(
        "SELECT a.code, a.name, a.type, \
         coalesce(sum(l.base_minor) FILTER (WHERE e.entry_date < $2::date), 0)::bigint, \
         coalesce(sum(l.base_minor) FILTER (WHERE ($2::date IS NULL OR e.entry_date >= $2::date) AND l.base_minor > 0), 0)::bigint, \
         coalesce(sum(l.base_minor) FILTER (WHERE ($2::date IS NULL OR e.entry_date >= $2::date) AND l.base_minor < 0), 0)::bigint, \
         sum(l.base_minor)::bigint \
         FROM ledger.line l JOIN ledger.entry e ON e.org_id = l.org_id AND e.entry_id = l.entry_id \
         JOIN ledger.account a ON a.org_id = l.org_id AND a.account_id = l.account_id \
         WHERE l.org_id = $1 AND e.posted_at IS NOT NULL AND ($3::date IS NULL OR e.entry_date <= $3::date) \
         AND (e.closes IS NULL OR e.entry_date IS DISTINCT FROM $3::date) \
         GROUP BY a.code, a.name, a.type ORDER BY a.code",
    )
    .bind(org.get())
    .bind(from)
    .bind(to)
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|(account, name, account_type, opening, debit, credit, closing)| {
            Ok(Balance {
                account,
                name,
                account_type: AccountType::parse(&account_type).map_err(refused)?,
                opening,
                debit,
                credit,
                closing,
            })
        })
        .collect()
}

/// One posted line of an account's ledger: its place, the entry it is in, its amounts, and the account's balance after it in base currency and in the line's currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerLine {
    pub seq: i64,
    pub date: Date,
    pub number: String,
    pub book: BookKind,
    pub memo: String,
    pub currency: String,
    pub amount: i64,
    pub base: i64,
    pub balance: i64,
    pub currency_balance: i64,
}

type LedgerRow = (i64, i32, i32, i32, String, String, String, String, i64, i64, i64, i64);

/// Up to `limit` of the account's posted lines dated in the period, by day and then posting, from just after the line at `after`, with the running balances from its first line.
pub async fn ledger(
    db: &mut PgConnection,
    org: OrgId,
    account: &str,
    period: Period,
    after: Option<i64>,
    limit: i64,
) -> Result<Vec<LedgerLine>, sqlx::Error> {
    let (from, to) = bounds(period);
    let rows: Vec<LedgerRow> = query_as(
        "SELECT seq, y, m, d, number, book, memo, currency, amount_minor, base_minor, balance, currency_balance FROM ( \
         SELECT row_number() OVER w AS seq, e.entry_date, extract(year FROM e.entry_date)::int AS y, \
         extract(month FROM e.entry_date)::int AS m, extract(day FROM e.entry_date)::int AS d, \
         e.number, e.book, e.memo, l.currency, l.amount_minor, l.base_minor, (sum(l.base_minor) OVER w)::bigint AS balance, \
         (sum(l.amount_minor) OVER (PARTITION BY l.currency ORDER BY e.entry_date, e.entry_id, l.line_no))::bigint AS currency_balance \
         FROM ledger.line l JOIN ledger.entry e ON e.org_id = l.org_id AND e.entry_id = l.entry_id \
         JOIN ledger.account a ON a.org_id = l.org_id AND a.account_id = l.account_id \
         WHERE l.org_id = $1 AND a.code = $2 AND e.posted_at IS NOT NULL AND ($4::date IS NULL OR e.entry_date <= $4::date) \
         WINDOW w AS (ORDER BY e.entry_date, e.entry_id, l.line_no)) t \
         WHERE ($3::date IS NULL OR entry_date >= $3::date) AND ($5::bigint IS NULL OR seq > $5) ORDER BY seq LIMIT $6",
    )
    .bind(org.get())
    .bind(account)
    .bind(from)
    .bind(to)
    .bind(after)
    .bind(limit)
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(
            |(seq, year, month, day, number, book, memo, currency, amount, base, balance, currency_balance)| {
                Ok(LedgerLine {
                    seq,
                    date: day_of(year, month, day)?,
                    number,
                    book: BookKind::parse(&book).map_err(refused)?,
                    memo,
                    currency,
                    amount,
                    base,
                    balance,
                    currency_balance,
                })
            },
        )
        .collect()
}

impl Shape for Balance {
    fn schema() -> Schema {
        Schema::Object(vec![
            field("account", "The account's code.", String::schema()),
            field("name", "The account's name.", String::schema()),
            field("account_type", "What the account holds.", AccountType::schema()),
            field(
                "opening",
                "Its balance before the period's first day in minor units of the base currency, a debit above zero.",
                minor(),
            ),
            field("debit", "The sum of its debits in the period.", minor()),
            field("credit", "The sum of its credits in the period, below zero.", minor()),
            field("closing", "Its balance at the period's end.", minor()),
        ])
    }
}

impl Shape for Totals {
    fn schema() -> Schema {
        Schema::Object(vec![
            field("opening", "The sum of the opening balances: zero.", minor()),
            field("debit", "The sum of the period's debits.", minor()),
            field(
                "credit",
                "The sum of the period's credits, the debits' negative.",
                minor(),
            ),
            field("closing", "The sum of the closing balances: zero.", minor()),
        ])
    }
}

impl Shape for TrialBalance {
    fn schema() -> Schema {
        Schema::Object(vec![
            field(
                "accounts",
                "Each account with a posted line by the period's end, by code, on one page.",
                <openbooks_core::Page<Balance>>::schema(),
            ),
            field("totals", "The totals of each column.", Totals::schema()),
        ])
    }
}

impl Shape for LedgerLine {
    fn schema() -> Schema {
        Schema::Object(vec![
            field(
                "seq",
                "The line's place in the account's ledger, from 1.",
                i64::schema(),
            ),
            field("date", "The day its entry is dated.", Date::schema()),
            field("number", "Its entry's number.", String::schema()),
            field("book", "The book its entry is in.", BookKind::schema()),
            field("memo", "What its entry is for.", String::schema()),
            field(
                "currency",
                "The code of the currency the amount is in.",
                String::schema(),
            ),
            field(
                "amount",
                "The amount in minor units, a debit above zero and a credit below.",
                minor(),
            ),
            field("base", "Its value in minor units of the base currency.", minor()),
            field(
                "balance",
                "The account's balance in base currency after this line.",
                minor(),
            ),
            field(
                "currency_balance",
                "The account's balance in the line's currency after this line, from its lines in that currency.",
                minor(),
            ),
        ])
    }
}
