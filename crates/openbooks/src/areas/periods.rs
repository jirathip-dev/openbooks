use openbooks_core::{Date, Month, OrgId, Word};
pub use openbooks_db::periods::MonthLock;
use openbooks_db::{periods, years};

use crate::kernel::{PAGE, paged};
use crate::openapi::{Json, map, text};
use crate::tools::rows;
use crate::{Area, Ask, Error, Host, Openbooks, Operation, Page, Reply, Rule, Work};

pub(super) const AREA: Area = Area::of(&[PERIODS, LOCK, REOPEN]).serve(serve);

impl Rule {
    pub const PERIOD_LOCKED: Self = Self::new("month {} is locked: nothing dated in it posts until it is reopened");
    pub const PERIOD_OPEN: Self = Self::new("month {} is not locked");
    pub const REASON_NEEDED: Self = Self::new("locking or reopening month {} needs a reason");
}

const PERIODS: Operation = crate::read!("periods", Word::Read, "Lists the months ever locked, by month, with whether each is locked now, the last reason and how often it was reopened, a page at a time.", {
    after: Option<String> = "The cursor from the last page's next; absent for the first page.",
} -> Page<MonthLock>);

const LOCK: Operation = crate::closed!("period.lock", Word::Approve, "Locks a month for a reason: every posting, void, settlement and import dated in it is refused until it is reopened.", {
    month: Month = "The month, written YYYY-MM.",
    reason: String = "Why it is locked.",
} -> ());

const REOPEN: Operation = crate::closed!("period.reopen", Word::Own, "Reopens a locked month of a year not closed for a reason, counting the reopening.", {
    month: Month = "The month, written YYYY-MM.",
    reason: String = "Why it is reopened.",
} -> ());

fn first_day(month: Month) -> Result<Date, Error> {
    Ok(Date::new(month.year(), month.month(), 1)?)
}

fn json(l: &MonthLock) -> Json {
    map([
        ("month", text(&l.month.to_string())),
        ("locked", Json::Bool(l.locked)),
        ("reason", text(&l.reason)),
        ("reopened", Json::Num(i64::from(l.reopened))),
    ])
}

fn serve(ask: Ask<'_>) -> Work<'_, Reply> {
    Box::pin(answer(ask))
}

async fn answer(ask: Ask<'_>) -> Result<Reply, Error> {
    if ask.tool != PERIODS.name() {
        return Err(Error::NoSuchTool(ask.tool.to_owned()));
    }
    let (n, after) = (i64::from(ask.rows()), ask.after()?);
    let found = periods::months(ask.db, ask.org, after.as_deref(), n).await?;
    Ok(rows(&found, json, |l| l.month.to_string()))
}

impl<H: Host + 'static> Openbooks<H> {
    /// One page of the months ever locked, by month, from just after the cursor `after`.
    pub async fn locked_months(&self, org: OrgId, after: Option<String>) -> Result<Page<MonthLock>, Error> {
        self.read(org, PERIODS, move |db| {
            Box::pin(async move {
                let items = periods::months(db, org, after.as_deref(), i64::from(PAGE) + 1).await?;
                Ok(paged(items, |l| l.month.to_string()))
            })
        })
        .await
    }

    /// Locks the month for the reason; a month locked already is refused.
    pub async fn lock_month(&self, org: OrgId, month: Month, reason: String) -> Result<(), Error> {
        let day = first_day(month)?;
        if reason.trim().is_empty() {
            return Err(Rule::REASON_NEEDED.broken_by(month));
        }
        let detail = format!("{month} {reason}");
        self.write(org, LOCK, periods::period_record(month), detail, None, move |db| {
            Box::pin(async move {
                if periods::locked(db, org, day).await? {
                    return Err(Rule::PERIOD_LOCKED.broken_by(month));
                }
                Ok(periods::lock(db, org, month, &reason).await?)
            })
        })
        .await
    }

    /// Reopens the locked month for the reason and counts it; a month not locked, or in a closed year, is refused.
    pub async fn reopen_month(&self, org: OrgId, month: Month, reason: String) -> Result<(), Error> {
        let day = first_day(month)?;
        if reason.trim().is_empty() {
            return Err(Rule::REASON_NEEDED.broken_by(month));
        }
        let detail = format!("{month} {reason}");
        self.write(org, REOPEN, periods::period_record(month), detail, None, move |db| {
            Box::pin(async move {
                if years::closed(db, org, day).await? {
                    return Err(Rule::YEAR_CLOSED.broken_by(month.year()));
                }
                if !periods::locked(db, org, day).await? {
                    return Err(Rule::PERIOD_OPEN.broken_by(month));
                }
                Ok(periods::reopen(db, org, month, &reason).await?)
            })
        })
        .await
    }
}
