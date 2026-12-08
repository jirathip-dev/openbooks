use openbooks_core::{Date, OrgId, Period, Refusal, Word};
use openbooks_db::chart;
use openbooks_db::reports;
pub use openbooks_db::reports::{Balance, LedgerLine, Totals, TrialBalance};
use sqlx::PgConnection;

use crate::kernel::{PAGE, paged};
use crate::openapi::{Json, map, text};
use crate::tools::rows;
use crate::{Area, Ask, Error, Host, Openbooks, Operation, Page, Reply, Rule, Work};

pub(super) const AREA: Area = Area::of(&[TRIAL_BALANCE, LEDGER]).serve(serve);

const TRIAL_BALANCE: Operation = crate::read!("trial_balance", Word::Reports, "The trial balance in base currency: each account's opening, debits, credits and closing for a period, or its balance as at a day; a year's closing entry dated on the period's last day is left out, so the year's profit and loss shows.", {
    from: Option<Date> = "The period's first day; absent, the balance as at `to`, with nothing opening.",
    to: Option<Date> = "The period's last day; absent, every posted entry.",
} -> TrialBalance);

const LEDGER: Operation = crate::read!("account_ledger", Word::Reports, "Lists an account's posted lines dated in a period, a page at a time, with its running balance in base currency and in each line's currency.", {
    account: String = "The account's code.",
    from: Option<Date> = "Only lines dated on or after this day; the balances still count the lines before it.",
    to: Option<Date> = "Only lines dated on or before this day.",
    after: Option<String> = "The cursor from the last page's next; absent for the first page.",
} -> Page<LedgerLine>);

impl<H: Host + 'static> Openbooks<H> {
    /// The trial balance for the period: each account's opening, debits, credits and closing in base currency, and their totals.
    pub async fn trial_balance(&self, org: OrgId, period: Period) -> Result<TrialBalance, Error> {
        self.read(org, TRIAL_BALANCE, move |db| {
            Box::pin(async move { trial(db, org, period).await })
        })
        .await
    }

    /// One page of the account's posted lines dated in the period, with its running balances, from just after the cursor `after`.
    pub async fn account_ledger(
        &self,
        org: OrgId,
        account: String,
        period: Period,
        after: Option<String>,
    ) -> Result<Page<LedgerLine>, Error> {
        let after = seq(after)?;
        self.read(org, LEDGER, move |db| {
            Box::pin(async move {
                let items = ledger(db, org, &account, period, after, i64::from(PAGE) + 1).await?;
                Ok(paged(items, |l| l.seq.to_string()))
            })
        })
        .await
    }
}

fn seq(after: Option<String>) -> Result<Option<i64>, Error> {
    let parsed = after.map(|a| a.parse::<i64>()).transpose();
    Ok(parsed.map_err(|_| Refusal::BAD_ID)?)
}

async fn trial(db: &mut PgConnection, org: OrgId, period: Period) -> Result<TrialBalance, Error> {
    let accounts = reports::balances(db, org, period).await?;
    let mut totals = Totals::default();
    for b in &accounts {
        let add = |sum: i64, n: i64| sum.checked_add(n).ok_or(Refusal::OVERFLOW);
        totals = Totals {
            opening: add(totals.opening, b.opening)?,
            debit: add(totals.debit, b.debit)?,
            credit: add(totals.credit, b.credit)?,
            closing: add(totals.closing, b.closing)?,
        };
    }
    Ok(TrialBalance { accounts, totals })
}

async fn ledger(
    db: &mut PgConnection,
    org: OrgId,
    account: &str,
    period: Period,
    after: Option<i64>,
    limit: i64,
) -> Result<Vec<LedgerLine>, Error> {
    if chart::account_by_code(db, org, account).await?.is_none() {
        return Err(Rule::NO_SUCH_ACCOUNT.broken_by(account));
    }
    Ok(reports::ledger(db, org, account, period, after, limit).await?)
}

fn balance(b: &Balance) -> Json {
    map([
        ("account", text(&b.account)),
        ("name", text(&b.name)),
        ("account_type", text(b.account_type.as_str())),
        ("opening", Json::Num(b.opening)),
        ("debit", Json::Num(b.debit)),
        ("credit", Json::Num(b.credit)),
        ("closing", Json::Num(b.closing)),
    ])
}

fn ledger_line(l: &LedgerLine) -> Json {
    map([
        ("seq", Json::Num(l.seq)),
        ("date", text(&l.date.to_string())),
        ("number", text(&l.number)),
        ("book", text(l.book.as_str())),
        ("memo", text(&l.memo)),
        ("currency", text(&l.currency)),
        ("amount", Json::Num(l.amount)),
        ("base", Json::Num(l.base)),
        ("balance", Json::Num(l.balance)),
        ("currency_balance", Json::Num(l.currency_balance)),
    ])
}

fn serve(ask: Ask<'_>) -> Work<'_, Reply> {
    Box::pin(answer(ask))
}

async fn answer(ask: Ask<'_>) -> Result<Reply, Error> {
    let (n, after, org, period) = (i64::from(ask.rows()), seq(ask.after()?)?, ask.org, ask.period()?);
    match ask.tool {
        "trial_balance" => {
            let found = trial(ask.db, org, period).await?;
            let t = found.totals;
            let totals = map([
                ("opening", Json::Num(t.opening)),
                ("debit", Json::Num(t.debit)),
                ("credit", Json::Num(t.credit)),
                ("closing", Json::Num(t.closing)),
            ]);
            let accounts = map([("items", Json::List(found.accounts.iter().map(balance).collect()))]);
            Ok(Reply::One(map([("accounts", accounts), ("totals", totals)])))
        }
        "account_ledger" => {
            let account = ask.argument("account").unwrap_or_default().to_owned();
            let found = ledger(ask.db, org, &account, period, after, n).await?;
            Ok(rows(&found, ledger_line, |l| l.seq.to_string()))
        }
        other => Err(Error::NoSuchTool(other.to_owned())),
    }
}
