use openbooks_core::{BookKind, Date, OrgId, Refusal, Word};
use openbooks_db::entries::{self, Source};
pub use openbooks_db::years::FiscalYear;
use openbooks_db::{books, chart, org, periods, years};
use sqlx::PgConnection;

use crate::kernel::{PAGE, paged};
use crate::openapi::{Json, map, maybe};
use crate::tools::rows;
use crate::{Area, Ask, Error, Host, Line, Openbooks, Operation, Page, Posting, Reply, Rule, Work};

pub(super) const AREA: Area = Area::of(&[YEARS, CLOSE, REOPEN]).serve(serve);

impl Rule {
    pub const YEAR_CLOSED: Self =
        Self::new("year {} is closed: nothing dated in it posts and none of its months reopens until it is reopened");
    pub const YEAR_OPEN: Self = Self::new("year {} is not closed");
    pub const EARLIER_YEAR_OPEN: Self = Self::new("year {} is open: a year closes only after the year before it");
    pub const LATER_YEAR_CLOSED: Self =
        Self::new("year {} is closed: a year reopens only while the year after it is open");
    pub const YEAR_REASON_NEEDED: Self = Self::new("reopening year {} needs a reason");
    pub const NO_RETAINED_EARNINGS: Self =
        Self::new("closing year {} needs an account with the role retained_earnings on its last day");
    pub const CLOSING_ENTRY: Self = Self::new("entry {} closes a year: reopen the year instead");
}

const YEARS: Operation = crate::read!("years", Word::Read, "Lists the years ever closed, by year, with whether each is closed now, the reason it was last reopened for and how often it was reopened, a page at a time.", {
    after: Option<String> = "The cursor from the last page's next; absent for the first page.",
} -> Page<FiscalYear>);

const CLOSE: Operation = crate::closed!("year.close", Word::Approve, "Closes a year once the year before it is closed: locks each of its months still open and posts one entry in the general book, dated its last day, that takes each income and expense account's balance to retained earnings.", {
    year: u16 = "The year, January to December.",
} -> ());

const REOPEN: Operation = crate::closed!("year.reopen", Word::Own, "Reopens a closed year while the year after it is open, for a reason: reverses its closing entry and counts the reopening; its months stay locked until each is reopened.", {
    year: u16 = "The year, January to December.",
    reason: String = "Why it is reopened.",
} -> ());

fn last_day(year: u16) -> Result<(Date, i16), Error> {
    let day = Date::new(year, 12, 31)?;
    Ok((day, i16::try_from(year).map_err(|_| Refusal::BAD_DATE)?))
}

fn json(y: &FiscalYear) -> Json {
    let json = map([
        ("year", Json::Num(i64::from(y.year))),
        ("closed", Json::Bool(y.closed)),
        ("reopened", Json::Num(i64::from(y.reopened))),
    ]);
    maybe(json, "reason", y.reason.as_ref())
}

fn cursor(y: &FiscalYear) -> String {
    format!("{:04}", y.year)
}

fn serve(ask: Ask<'_>) -> Work<'_, Reply> {
    Box::pin(answer(ask))
}

async fn answer(ask: Ask<'_>) -> Result<Reply, Error> {
    if ask.tool != YEARS.name() {
        return Err(Error::NoSuchTool(ask.tool.to_owned()));
    }
    let (n, after) = (i64::from(ask.rows()), ask.after()?);
    let found = years::years(ask.db, ask.org, after.as_deref(), n).await?;
    Ok(rows(&found, json, cursor))
}

async fn closing_posting(db: &mut PgConnection, org: OrgId, year: u16, last: Date) -> Result<Option<Posting>, Error> {
    let results = years::results(db, org, last).await?;
    if results.is_empty() {
        return Ok(None);
    }
    let roles = chart::roles_on(db, org, last).await?;
    let retained = roles.into_iter().find(|r| r.role == "retained_earnings");
    let retained = retained.ok_or_else(|| Rule::NO_RETAINED_EARNINGS.broken_by(year))?;
    let base = org::base_currency(db, org).await?.ok_or(Refusal::BAD_ID)?;
    let line = |account: String, base_minor: i64, dimensions| Line {
        account,
        contact: None,
        currency: base.clone(),
        amount: base_minor,
        base: base_minor,
        dimensions,
    };
    let amounts: Vec<i64> = results.iter().map(|r| r.base).collect();
    let closed = openbooks_core::closing_legs(&amounts)?;
    let mut lines = Vec::with_capacity(closed.len());
    for (r, base_minor) in results.into_iter().zip(&closed) {
        lines.push(line(r.account, *base_minor, r.dimensions));
    }
    if let Some(&carried) = closed.last() {
        lines.push(line(retained.account, carried, [None, None, None]));
    }
    Ok(Some(Posting {
        book: BookKind::General,
        date: last,
        memo: format!("Closes year {year}"),
        lines,
    }))
}

async fn post(db: &mut PgConnection, org: OrgId, posting: &Posting, from: Source<'_>) -> Result<(), Error> {
    let number = books::take_number(db, org, None, Some(BookKind::General), posting.date).await?;
    let number = number.ok_or_else(|| Rule::NO_SUCH_SERIES.broken_by(BookKind::General.as_str()))?;
    Ok(entries::post(db, org, posting, &number, from).await?)
}

impl<H: Host + 'static> Openbooks<H> {
    /// One page of the years ever closed, by year, from just after the cursor `after`.
    pub async fn years(&self, org: OrgId, after: Option<String>) -> Result<Page<FiscalYear>, Error> {
        self.read(org, YEARS, move |db| {
            Box::pin(async move {
                let items = years::years(db, org, after.as_deref(), i64::from(PAGE) + 1).await?;
                Ok(paged(items, cursor))
            })
        })
        .await
    }

    /// Closes the year: locks its open months and posts its closing entry to retained earnings; a closed year, or one whose year before is open, is refused.
    pub async fn close_year(&self, org: OrgId, year: u16) -> Result<(), Error> {
        let (last, key) = last_day(year)?;
        let first = Date::new(year, 1, 1)?;
        self.write(org, CLOSE, years::year_record(key), year.to_string(), None, move |db| {
            Box::pin(async move {
                if years::closed(db, org, last).await? {
                    return Err(Rule::YEAR_CLOSED.broken_by(year));
                }
                let before = year.saturating_sub(1);
                if years::posted_before(db, org, first).await?
                    && !years::closed(db, org, Date::new(before, 12, 31)?).await?
                {
                    return Err(Rule::EARLIER_YEAR_OPEN.broken_by(before));
                }
                years::close(db, org, key).await?;
                if let Some(posting) = closing_posting(db, org, year, last).await? {
                    let from = Source {
                        closes: Some(key),
                        ..Source::default()
                    };
                    post(db, org, &posting, from).await?;
                }
                Ok(periods::lock_year(db, org, key, &format!("Year {year} closed")).await?)
            })
        })
        .await
    }

    /// Reopens the closed year for the reason and counts it, reversing its closing entry; its months stay locked, and a year whose year after is closed is refused.
    pub async fn reopen_year(&self, org: OrgId, year: u16, reason: String) -> Result<(), Error> {
        let (last, key) = last_day(year)?;
        if reason.trim().is_empty() {
            return Err(Rule::YEAR_REASON_NEEDED.broken_by(year));
        }
        let detail = format!("{year} {reason}");
        self.write(org, REOPEN, years::year_record(key), detail, None, move |db| {
            Box::pin(async move {
                if !years::closed(db, org, last).await? {
                    return Err(Rule::YEAR_OPEN.broken_by(year));
                }
                let after = year.saturating_add(1);
                if after <= 9999 && years::closed(db, org, Date::new(after, 12, 31)?).await? {
                    return Err(Rule::LATER_YEAR_CLOSED.broken_by(after));
                }
                if let Some(number) = years::closing_entry(db, org, key).await? {
                    let posting = Posting {
                        book: BookKind::General,
                        date: last,
                        memo: format!("Reverses {number}"),
                        lines: entries::negated(entries::lines(db, org, &number).await?)?,
                    };
                    let from = Source {
                        reverses: Some(&number),
                        closes: Some(key),
                        ..Source::default()
                    };
                    post(db, org, &posting, from).await?;
                }
                Ok(years::reopen(db, org, key, &reason).await?)
            })
        })
        .await
    }
}
