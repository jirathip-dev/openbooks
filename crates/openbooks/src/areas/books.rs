use openbooks_core::{BookKind, IdempotencyKey, OrgId, Word};
use openbooks_db::books;
pub use openbooks_db::books::{Book, NumberSeries};
use sqlx::PgConnection;

use crate::kernel::{PAGE, paged};
use crate::openapi::{Json, map, text};
use crate::{Area, Ask, Error, Host, Openbooks, Operation, Pack, Page, Reply, Rule, Work};

pub(super) const AREA: Area = Area::of(&[BOOKS_LIST, SAVE_BOOK, SERIES, ADD_SERIES, SERIES_OFFSET])
    .serve(serve)
    .open(open);

impl Rule {
    pub const BAD_CODE: Self = Self::new("a code is letters and digits, not {}");
    pub const DOCUMENT_HAS_SERIES: Self = Self::new("{} has its own series already");
    pub const NO_SUCH_SERIES: Self = Self::new("the company has no series {}");
    pub const SERIES_NUMBERED: Self = Self::new("series {} has given numbers: its year offset stays");
}

const BOOKS_LIST: Operation =
    crate::read!("books", Word::Read, "Lists the company's five books in its order.", {} -> Page<Book>);

const SAVE_BOOK: Operation = crate::closed!("book.save", Word::Approve, "Gives a book its code, place and name; the numbers it gave keep theirs.", {
    kind: BookKind = "Which of the five books.",
    code: String = "Its code, letters and digits, unique among the books.",
    order: u16 = "Its place in the list, from 1.",
    name: String = "Its name.",
} -> ());

const SERIES: Operation = crate::read!("series", Word::Read, "Lists the company's number series by code, a page at a time.", {
    after: Option<String> = "The cursor from the last page's next; absent for the first page.",
} -> Page<NumberSeries>);

const ADD_SERIES: Operation = crate::closed!("series.add", Word::Approve, "Gives a document kind its own number series, in a book if the kind posts.", {
    code: String = "The series' code, letters and digits, unique among the series.",
    document: String = "The document kind it numbers.",
    book: Option<BookKind> = "The book the kind posts in; absent for a kind that posts nothing.",
    year_offset: u16 = "The years its numbers count ahead of the calendar's.",
} -> ())
.creates();

const SERIES_OFFSET: Operation = crate::closed!("series.offset", Word::Approve, "Sets the years a series' numbers count ahead, until it gives its first number.", {
    code: String = "The series' code.",
    year_offset: u16 = "The years its numbers count ahead of the calendar's.",
} -> ());

fn code(code: &str) -> Result<(), Error> {
    if !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric()) {
        Ok(())
    } else {
        Err(Rule::BAD_CODE.broken_by(format!("{code:?}")))
    }
}

fn serve(ask: Ask<'_>) -> Work<'_, Reply> {
    Box::pin(answer(ask))
}

async fn answer(ask: Ask<'_>) -> Result<Reply, Error> {
    if ask.tool == BOOKS_LIST.name() {
        let items = books::books(ask.db, ask.org).await?;
        return Ok(Reply::One(Json::List(items.iter().map(book).collect())));
    }
    if ask.tool != SERIES.name() {
        return Err(Error::NoSuchTool(ask.tool.to_owned()));
    }
    let (n, after) = (i64::from(ask.rows()), ask.after()?);
    let items = books::series(ask.db, ask.org, after.as_deref(), n).await?;
    Ok(Reply::Rows(items.iter().map(|s| (series(s), s.code.clone())).collect()))
}

fn book(b: &Book) -> Json {
    map([
        ("kind", text(b.kind.as_str())),
        ("code", text(&b.code)),
        ("order", Json::Num(i64::from(b.order))),
        ("name", text(&b.name)),
    ])
}

fn series(s: &NumberSeries) -> Json {
    let mut json = map([
        ("code", text(&s.code)),
        ("year_offset", Json::Num(i64::from(s.year_offset))),
        ("imported", Json::Bool(s.imported)),
    ]);
    if let Some(book) = s.book {
        json = json.with("book", text(book.as_str()));
    }
    if let Some(document) = &s.document {
        json = json.with("document", text(document));
    }
    json
}

fn open<'c>(db: &'c mut PgConnection, org: OrgId, pack: &'c dyn Pack) -> Work<'c, ()> {
    Box::pin(start(db, org, pack))
}

async fn start(db: &mut PgConnection, org: OrgId, pack: &dyn Pack) -> Result<(), Error> {
    let names = pack.books();
    let made: Vec<Book> = (1..)
        .zip(BookKind::ALL)
        .map(|(order, kind)| Book {
            kind,
            code: names.of(kind).code.to_owned(),
            order,
            name: names.of(kind).name.to_owned(),
        })
        .collect();
    let series: Vec<NumberSeries> = pack
        .series()
        .iter()
        .map(|s| NumberSeries {
            code: s.code.to_owned(),
            book: s.book,
            document: Some(s.document.to_owned()),
            year_offset: 0,
            imported: false,
        })
        .collect();
    Ok(books::open(db, org, &made, &series).await?)
}

impl<H: Host + 'static> Openbooks<H> {
    /// The company's five books in its order.
    pub async fn books(&self, org: OrgId) -> Result<Page<Book>, Error> {
        self.read(org, BOOKS_LIST, move |db| {
            Box::pin(async move {
                let items = books::books(db, org).await?;
                Ok(Page { items, next: None })
            })
        })
        .await
    }

    /// Gives a book its code, place and name; numbers given already keep theirs.
    pub async fn save_book(&self, org: OrgId, book: Book) -> Result<(), Error> {
        code(&book.code)?;
        let detail = format!("{} {} {} {}", book.kind.as_str(), book.code, book.order, book.name);
        self.write(org, SAVE_BOOK, books::book_record(book.kind), detail, None, move |db| {
            Box::pin(async move {
                match books::book_with_code(db, org, &book.code).await? {
                    Some(kind) if kind != book.kind => Err(Rule::CODE_TAKEN.broken_by(book.code)),
                    _ => Ok(books::save_book(db, org, &book).await?),
                }
            })
        })
        .await
    }

    /// One page of the number series by code, from just after the cursor `after`.
    pub async fn series(&self, org: OrgId, after: Option<String>) -> Result<Page<NumberSeries>, Error> {
        self.read(org, SERIES, move |db| {
            Box::pin(async move {
                let items = books::series(db, org, after.as_deref(), i64::from(PAGE) + 1).await?;
                Ok(paged(items, |s| s.code.clone()))
            })
        })
        .await
    }

    /// Gives a document kind its own series, in the book it posts in; sent again with its key, it adds one.
    pub async fn add_series(
        &self,
        org: OrgId,
        code: String,
        document: String,
        book: Option<BookKind>,
        year_offset: u16,
        key: Option<IdempotencyKey>,
    ) -> Result<(), Error> {
        self::code(&code)?;
        let detail = format!(
            "{code} {document} {} +{year_offset}",
            book.map_or("no book", BookKind::as_str)
        );
        let record = books::series_record(&code);
        self.write(org, ADD_SERIES, record, detail, key, move |db| {
            Box::pin(async move {
                if books::series_by_code(db, org, &code).await?.is_some() {
                    return Err(Rule::CODE_TAKEN.broken_by(code));
                }
                if books::series_for(db, org, &document).await?.is_some() {
                    return Err(Rule::DOCUMENT_HAS_SERIES.broken_by(document));
                }
                let series = NumberSeries {
                    code,
                    book,
                    document: Some(document),
                    year_offset,
                    imported: false,
                };
                Ok(books::add_series(db, org, &series).await?)
            })
        })
        .await
    }

    /// Sets the years a series' numbers count ahead; once it has given a number, they stay.
    pub async fn set_year_offset(&self, org: OrgId, code: String, year_offset: u16) -> Result<(), Error> {
        let detail = format!("{code} +{year_offset}");
        let record = books::series_record(&code);
        self.write(org, SERIES_OFFSET, record, detail, None, move |db| {
            Box::pin(async move {
                if books::series_by_code(db, org, &code).await?.is_none() {
                    return Err(Rule::NO_SUCH_SERIES.broken_by(code));
                }
                if books::numbered(db, org, &code).await? {
                    return Err(Rule::SERIES_NUMBERED.broken_by(code));
                }
                Ok(books::set_year_offset(db, org, &code, year_offset).await?)
            })
        })
        .await
    }
}
