use std::fmt::Write as _;

use openbooks_core::{BookKind, Currency, Date, IdempotencyKey, OrgId, Origin, Period, Refusal, Word};
use openbooks_db::entries::{self, Source};
pub use openbooks_db::entries::{Entry, Line, PostedEntry, Posting};
use openbooks_db::{books, chart, contacts, org, periods, years};
use sqlx::PgConnection;

use crate::kernel::{PAGE, paged};
use crate::openapi::{Json, map, maybe, text};
use crate::tools::rows;
use crate::{Area, Ask, Error, Host, Openbooks, Operation, Page, Reply, Rule, Work};

pub(super) const AREA: Area = Area::of(&[ENTRIES, ENTRY, POST, IMPORT, REVERSE]).serve(serve);

impl Rule {
    pub const NO_LINES: Self = Self::new("an entry has at least one line");
    pub const UNBALANCED: Self =
        Self::new("the entry is off by {} in base currency: its lines' base values sum to zero");
    pub const BASE_VALUE: Self = Self::new("a line in the base currency {} is worth its amount");
    pub const ACCOUNT_INACTIVE: Self = Self::new("account {} takes no new lines");
    pub const NO_SUCH_VALUE: Self = Self::new("no dimension kind in use has the active value {}");
    pub const DIMENSION_MISSING: Self = Self::new("a line on account {} lacks a dimension value the account requires");
    pub const CASH_NEEDED: Self =
        Self::new("an entry in the {} book moves cash: one of its lines is on a cash account");
    pub const NO_CASH: Self = Self::new("cash moves only through the receipts and payments books, not the {} book");
    pub const CONTROL_BOOK: Self = Self::new("account {} is a control account: only its own books post to it");
    pub const ORIGIN_TAKEN: Self = Self::new("the books hold an entry from {} already");
    pub const IMPORT_CHANGED: Self = Self::new("the entry from {} was imported with other content: reverse it instead");
    pub const NUMBER_TAKEN: Self = Self::new("the number {} is given already");
    pub const NOT_IMPORTED: Self = Self::new("series {} numbers new entries: old numbers go in a series of their own");
    pub const NO_SUCH_ENTRY: Self = Self::new("the books have no entry {}");
    pub const REVERSED: Self = Self::new("entry {} is reversed already");
}

const ENTRIES: Operation = crate::read!("entries", Word::Read, "Lists a book's posted entries dated in a period, by series and then number, a page at a time.", {
    book: BookKind = "Which of the five books.",
    from: Option<Date> = "Only entries dated on or after this day.",
    to: Option<Date> = "Only entries dated on or before this day.",
    after: Option<String> = "The cursor from the last page's next; absent for the first page.",
} -> Page<Entry>);

const ENTRY: Operation = crate::read!("entry", Word::Read, "Reads one posted entry by its number, with its lines.", {
    number: String = "The entry's number.",
} -> PostedEntry);

const POST: Operation = crate::closed!("entry.post", Word::Approve, "Posts a host's or a pack's entry in one book under the book's next number; it must balance in base currency.", {
    origin: String = "The host's or pack's own reference for the entry, unique in the company.",
    book: BookKind = "The one book it goes in.",
    date: Date = "The day it is dated.",
    memo: String = "What it is for.",
    lines: Page<Line> = "Its lines, in order, as one page with no next.",
} -> String)
.creates();

const IMPORT: Operation = crate::closed!("entry.import", Word::Approve, "Imports an entry from before with its old number, kept in a series marked imported; the same entry again writes nothing.", {
    series: String = "The code of the imported series its number is kept in; made on its first use.",
    origin: String = "The old system's reference for the entry, unique in the company.",
    number: String = "The number it had there.",
    book: BookKind = "The one book it goes in.",
    date: Date = "The day it is dated.",
    memo: String = "What it is for.",
    lines: Page<Line> = "Its lines, in order, as one page with no next.",
} -> ());

const REVERSE: Operation = crate::closed!("entry.reverse", Word::Approve, "Reverses a posted entry with one in the same book under its next number, naming the entry it reverses.", {
    number: String = "The number of the entry to reverse.",
    date: Date = "The day the reversal is dated.",
} -> String);

/// A posting that keeps the books' rules: its year is not closed and its month is not locked, it balances in base currency, it is in one book, cash and control accounts appear only in the books they belong to, and each line carries the dimensions its account requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedPosting(Posting);

impl CheckedPosting {
    pub fn posting(&self) -> &Posting {
        &self.0
    }

    pub(crate) async fn check(db: &mut PgConnection, org: OrgId, posting: Posting) -> Result<Self, Error> {
        if years::closed(db, org, posting.date).await? {
            return Err(Rule::YEAR_CLOSED.broken_by(posting.date.month().year()));
        }
        if periods::locked(db, org, posting.date).await? {
            return Err(Rule::PERIOD_LOCKED.broken_by(posting.date.month()));
        }
        balanced(db, org, &posting).await?;
        for line in &posting.lines {
            fits(db, org, line).await?;
        }
        in_its_book(db, org, &posting).await?;
        Ok(Self(posting))
    }

    pub(crate) async fn reversing(db: &mut PgConnection, org: OrgId, number: &str, on: Date) -> Result<Self, Error> {
        let found = entries::entry_by_number(db, org, number).await?;
        let found = found.ok_or_else(|| Rule::NO_SUCH_ENTRY.broken_by(number))?;
        if found.reversed_by.is_some() {
            return Err(Rule::REVERSED.broken_by(number));
        }
        if years::closes(db, org, number).await? {
            return Err(Rule::CLOSING_ENTRY.broken_by(number));
        }
        let lines = entries::negated(entries::lines(db, org, number).await?)?;
        let posting = Posting {
            book: found.book,
            date: on,
            memo: format!("Reverses {number}"),
            lines,
        };
        Self::check(db, org, posting).await
    }
}

async fn balanced(db: &mut PgConnection, org: OrgId, posting: &Posting) -> Result<(), Error> {
    if posting.lines.is_empty() {
        return Err(Rule::NO_LINES.broken());
    }
    let base = org::base_currency(db, org).await?.ok_or(Refusal::BAD_ID)?;
    let mut bases = Vec::with_capacity(posting.lines.len());
    for line in &posting.lines {
        Currency::new(&line.currency, 0)?;
        if line.currency == base && line.amount != line.base {
            return Err(Rule::BASE_VALUE.broken_by(&base));
        }
        bases.push(line.base);
    }
    match openbooks_core::posting_imbalance(&bases)? {
        None => Err(Rule::NO_LINES.broken()),
        Some(0) => Ok(()),
        Some(sum) => Err(Rule::UNBALANCED.broken_by(sum)),
    }
}

async fn fits(db: &mut PgConnection, org: OrgId, line: &Line) -> Result<(), Error> {
    let account = chart::account_by_code(db, org, &line.account).await?;
    let account = account.ok_or_else(|| Rule::NO_SUCH_ACCOUNT.broken_by(&line.account))?;
    if !account.active {
        return Err(Rule::ACCOUNT_INACTIVE.broken_by(&line.account));
    }
    if let Some(code) = &line.contact
        && contacts::contact_by(db, org, code, false).await?.is_none()
    {
        return Err(Rule::NO_SUCH_CONTACT.broken_by(code));
    }
    for (slot, value) in (1_u16..).zip(&line.dimensions) {
        let Some(code) = value else { continue };
        let found = chart::value_by_code(db, org, slot, code).await?;
        if !found.is_some_and(|v| v.active) {
            return Err(Rule::NO_SUCH_VALUE.broken_by(format!("{slot}:{code}")));
        }
    }
    for slot in chart::required_slots(db, org, &line.account).await? {
        let carried = line.dimensions.get(usize::from(slot).saturating_sub(1));
        if !carried.is_some_and(Option::is_some) {
            return Err(Rule::DIMENSION_MISSING.broken_by(&line.account));
        }
    }
    Ok(())
}

async fn in_its_book(db: &mut PgConnection, org: OrgId, posting: &Posting) -> Result<(), Error> {
    let book = posting.book;
    let on = |codes: &[String]| posting.lines.iter().find(|l| codes.contains(&l.account));
    let cash = chart::under_role(db, org, "cash", posting.date).await?;
    let moves_cash = on(&cash).is_some();
    let banks = matches!(book, BookKind::Receipts | BookKind::Payments);
    if banks && !moves_cash {
        return Err(Rule::CASH_NEEDED.broken_by(book.as_str()));
    }
    if !banks && moves_cash {
        return Err(Rule::NO_CASH.broken_by(book.as_str()));
    }
    for (role, own) in [
        ("receivables", [BookKind::Sales, BookKind::Receipts]),
        ("payables", [BookKind::Purchases, BookKind::Payments]),
    ] {
        let control = chart::under_role(db, org, role, posting.date).await?;
        if let Some(line) = on(&control).filter(|_| !own.contains(&book)) {
            return Err(Rule::CONTROL_BOOK.broken_by(&line.account));
        }
    }
    Ok(())
}

async fn next_number(db: &mut PgConnection, org: OrgId, posting: &Posting) -> Result<String, Error> {
    let number = books::take_number(db, org, None, Some(posting.book), posting.date).await?;
    number.ok_or_else(|| Rule::NO_SUCH_SERIES.broken_by(posting.book.as_str()))
}

/// An entry from before the books were kept here: the old system's reference, the number it had there, and the posting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    pub origin: Origin,
    pub number: String,
    pub posting: Posting,
}

impl Imported {
    fn content(&self) -> String {
        let p = &self.posting;
        let mut text = format!("{:?} {} {} {:?}\n", self.number, p.book.as_str(), p.date, p.memo);
        for l in &p.lines {
            let line = format!(
                "{:?} {:?} {} {} {:?}",
                l.account, l.currency, l.amount, l.base, l.dimensions
            );
            let contact = l.contact.as_ref().map_or_else(String::new, |c| format!(" {c:?}"));
            writeln!(text, "{line}{contact}").unwrap_or_default();
        }
        text
    }
}

async fn keep_in(db: &mut PgConnection, org: OrgId, series: &str, imported: &Imported) -> Result<(), Error> {
    match books::series_by_code(db, org, series).await? {
        Some(found) if !found.imported => return Err(Rule::NOT_IMPORTED.broken_by(series)),
        Some(_) => {}
        None => {
            let made = books::NumberSeries {
                code: series.to_owned(),
                book: None,
                document: None,
                year_offset: 0,
                imported: true,
            };
            books::add_series(db, org, &made).await?;
        }
    }
    if entries::origin_taken(db, org, &imported.origin).await? {
        return Err(Rule::ORIGIN_TAKEN.broken_by(imported.origin.as_str()));
    }
    if imported.number.is_empty() || books::number_given(db, org, &imported.number).await? {
        return Err(Rule::NUMBER_TAKEN.broken_by(&imported.number));
    }
    Ok(books::keep_number(db, org, series, imported.posting.date, &imported.number).await?)
}

/// The company's entries: posting a host's or pack's, reversing one, and reading them by book and by number.
pub struct Entries<'a, H>(&'a Openbooks<H>);

impl<H: Host + 'static> Openbooks<H> {
    pub fn entries(&self) -> Entries<'_, H> {
        Entries(self)
    }

    /// Imports entries from before with their old numbers, kept in the imported series `series`; an entry imported already writes nothing, and one whose content changed refuses the run.
    pub async fn import_entries(&self, org: OrgId, series: String, list: Vec<Imported>) -> Result<usize, Error> {
        books_code(&series)?;
        let probes: Vec<(Origin, String)> = list.iter().map(|i| (i.origin.clone(), i.content())).collect();
        let seen = self
            .read(org, IMPORT, move |db| {
                Box::pin(async move {
                    let mut seen = Vec::with_capacity(probes.len());
                    for (origin, content) in &probes {
                        seen.push(entries::imported_as(db, org, origin, content).await?);
                    }
                    Ok(seen)
                })
            })
            .await?;
        if let Some((changed, _)) = list.iter().zip(&seen).find(|(_, s)| **s == Some(false)) {
            return Err(Rule::IMPORT_CHANGED.broken_by(changed.origin.as_str()));
        }
        let new: Vec<Imported> = list
            .into_iter()
            .zip(seen)
            .filter(|(_, s)| s.is_none())
            .map(|(i, _)| i)
            .collect();
        let count = new.len();
        for imported in new {
            let series = series.clone();
            let detail = format!("{} {} {series}", imported.origin.as_str(), imported.number);
            let record = entries::entry_record(&imported.origin);
            self.write(org, IMPORT, record, detail, None, move |db| {
                Box::pin(async move {
                    keep_in(db, org, &series, &imported).await?;
                    let content = imported.content();
                    let checked = CheckedPosting::check(db, org, imported.posting).await?;
                    let from = Source {
                        origin: Some(&imported.origin),
                        content: Some(&content),
                        reverses: None,
                        closes: None,
                    };
                    Ok(entries::post(db, org, checked.posting(), &imported.number, from).await?)
                })
            })
            .await?;
        }
        Ok(count)
    }
}

fn books_code(code: &str) -> Result<(), Error> {
    if !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric()) {
        Ok(())
    } else {
        Err(Rule::BAD_CODE.broken_by(format!("{code:?}")))
    }
}

impl<H: Host + 'static> Entries<'_, H> {
    /// Posts a host's or pack's entry under its book's next number, which it answers; sent again with its key, it posts one.
    pub async fn post(
        &self,
        org: OrgId,
        origin: Origin,
        posting: Posting,
        key: Option<IdempotencyKey>,
    ) -> Result<String, Error> {
        let detail = format!("{} {} {}", origin.as_str(), posting.book.as_str(), posting.date);
        let record = entries::entry_record(&origin);
        self.0
            .write(org, POST, record, detail, key, move |db| {
                Box::pin(async move {
                    if entries::origin_taken(db, org, &origin).await? {
                        return Err(Rule::ORIGIN_TAKEN.broken_by(origin.as_str()));
                    }
                    let checked = CheckedPosting::check(db, org, posting).await?;
                    let number = next_number(db, org, checked.posting()).await?;
                    let from = Source {
                        origin: Some(&origin),
                        ..Source::default()
                    };
                    entries::post(db, org, checked.posting(), &number, from).await?;
                    Ok(number)
                })
            })
            .await
    }

    /// Reverses the posted entry with the number by one in the same book, dated `on`, under the book's next number, which it answers.
    pub async fn reverse(&self, org: OrgId, number: String, on: Date) -> Result<String, Error> {
        let detail = format!("{number} on {on}");
        let record = entries::reversal_record(&number);
        self.0
            .write(org, REVERSE, record, detail, None, move |db| {
                Box::pin(async move {
                    let checked = CheckedPosting::reversing(db, org, &number, on).await?;
                    let reversal = next_number(db, org, checked.posting()).await?;
                    let from = Source {
                        reverses: Some(&number),
                        ..Source::default()
                    };
                    entries::post(db, org, checked.posting(), &reversal, from).await?;
                    Ok(reversal)
                })
            })
            .await
    }

    /// One page of a book's posted entries dated in the period, by series and then number, from just after the cursor `after`.
    pub async fn book(
        &self,
        org: OrgId,
        book: BookKind,
        period: Period,
        after: Option<String>,
    ) -> Result<Page<Entry>, Error> {
        self.0
            .read(org, ENTRIES, move |db| {
                Box::pin(async move {
                    let items = entries::entries(db, org, book, period, after.as_deref(), i64::from(PAGE) + 1).await?;
                    Ok(paged(items, |e| e.number.clone()))
                })
            })
            .await
    }

    /// The posted entry with the number, with its lines.
    pub async fn entry(&self, org: OrgId, number: String) -> Result<PostedEntry, Error> {
        self.0
            .read(org, ENTRY, move |db| {
                Box::pin(async move { posted(db, org, &number).await })
            })
            .await
    }
}

async fn posted(db: &mut PgConnection, org: OrgId, number: &str) -> Result<PostedEntry, Error> {
    let entry = entries::entry_by_number(db, org, number).await?;
    let entry = entry.ok_or_else(|| Rule::NO_SUCH_ENTRY.broken_by(number))?;
    let lines = entries::lines(db, org, number).await?;
    Ok(PostedEntry { entry, lines })
}

fn entry(e: &Entry) -> Json {
    let mut json = map([
        ("number", text(&e.number)),
        ("series", text(&e.series)),
        ("book", text(e.book.as_str())),
        ("date", text(&e.date.to_string())),
        ("memo", text(&e.memo)),
        ("imported", Json::Bool(e.imported)),
    ]);
    for (key, value) in [
        ("origin", &e.origin),
        ("reverses", &e.reverses),
        ("reversed_by", &e.reversed_by),
    ] {
        json = maybe(json, key, value.as_ref());
    }
    json
}

fn line(l: &Line) -> Json {
    let mut json = map([
        ("account", text(&l.account)),
        ("currency", text(&l.currency)),
        ("amount", Json::Num(l.amount)),
        ("base", Json::Num(l.base)),
    ]);
    json = maybe(json, "contact", l.contact.as_ref());
    for (key, value) in ["slot1", "slot2", "slot3"].into_iter().zip(&l.dimensions) {
        json = maybe(json, key, value.as_ref());
    }
    json
}

fn serve(ask: Ask<'_>) -> Work<'_, Reply> {
    Box::pin(answer(ask))
}

async fn answer(ask: Ask<'_>) -> Result<Reply, Error> {
    let (n, after, org) = (i64::from(ask.rows()), ask.after()?, ask.org);
    match ask.tool {
        "entries" => {
            let book = BookKind::parse(ask.argument("book").unwrap_or_default())?;
            let found = entries::entries(ask.db, org, book, ask.period()?, after.as_deref(), n).await?;
            Ok(rows(&found, entry, |e| e.number.clone()))
        }
        "entry" => {
            let number = ask.argument("number").unwrap_or_default().to_owned();
            let found = posted(ask.db, org, &number).await?;
            let lines = map([("items", Json::List(found.lines.iter().map(line).collect()))]);
            Ok(Reply::One(map([("entry", entry(&found.entry)), ("lines", lines)])))
        }
        other => Err(Error::NoSuchTool(other.to_owned())),
    }
}
