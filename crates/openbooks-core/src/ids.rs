use std::fmt;

use crate::{Refusal, Scalar, Schema, Shape};

impl Refusal {
    pub const BAD_ID: Self = Self::Rule("an id is above zero");
    pub const BAD_MONTH: Self = Self::Rule("a month is 1 to 12 in a year 1 to 9999");
    pub const BAD_DATE: Self = Self::Rule("a date is a day its month has, in a year 1 to 9999");
    pub const BAD_KEY: Self = Self::Rule("an idempotency key is 1 to 255 visible characters");
    pub const BAD_ORIGIN: Self = Self::Rule("an origin is 1 to 255 visible characters");
    pub const BAD_BOOK_KIND: Self = Self::Rule("a book is general, receipts, payments, purchases or sales");
}

macro_rules! id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(i64);

        impl $name {
            pub fn new(value: i64) -> Result<Self, Refusal> {
                if value > 0 {
                    Ok(Self(value))
                } else {
                    Err(Refusal::BAD_ID)
                }
            }

            pub fn get(self) -> i64 {
                self.0
            }
        }
    };
}

id!(OrgId, "An organisation that keeps a set of books.");
id!(UserId, "A person who signs in.");
id!(ProjectId, "A project whose costs and income are tracked apart.");

/// One of the five books a company keeps, fixed in kind; the company names each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BookKind {
    General,
    Receipts,
    Payments,
    Purchases,
    Sales,
}

impl BookKind {
    pub const ALL: [Self; 5] = [
        Self::General,
        Self::Receipts,
        Self::Payments,
        Self::Purchases,
        Self::Sales,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Receipts => "receipts",
            Self::Payments => "payments",
            Self::Purchases => "purchases",
            Self::Sales => "sales",
        }
    }

    pub fn parse(text: &str) -> Result<Self, Refusal> {
        Self::ALL
            .into_iter()
            .find(|k| k.as_str() == text)
            .ok_or(Refusal::BAD_BOOK_KIND)
    }
}

/// A calendar month of a year, the unit of a period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Month {
    year: u16,
    month: u8,
}

impl Month {
    pub fn new(year: u16, month: u8) -> Result<Self, Refusal> {
        if (1..=9999).contains(&year) && (1..=12).contains(&month) {
            Ok(Self { year, month })
        } else {
            Err(Refusal::BAD_MONTH)
        }
    }

    pub fn year(self) -> u16 {
        self.year
    }

    pub fn month(self) -> u8 {
        self.month
    }
}

macro_rules! token {
    ($name:ident, $refusal:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: &str) -> Result<Self, Refusal> {
                if (1..=255).contains(&value.len()) && value.chars().all(|c| c.is_ascii_graphic()) {
                    Ok(Self(value.to_owned()))
                } else {
                    Err(Refusal::$refusal)
                }
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
    };
}

token!(
    IdempotencyKey,
    BAD_KEY,
    "The caller's key for one create: sent again, it gets the first answer."
);
token!(
    Origin,
    BAD_ORIGIN,
    "The host's own reference for a change its code made, so it knows its own events."
);

/// A calendar day: a month of a year and a day that month has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    month: Month,
    day: u8,
}

impl Date {
    pub fn new(year: u16, month: u8, day: u8) -> Result<Self, Refusal> {
        let month = Month::new(year, month).map_err(|_| Refusal::BAD_DATE)?;
        let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
        let days = match month.month() {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        if (1..=days).contains(&day) {
            Ok(Self { month, day })
        } else {
            Err(Refusal::BAD_DATE)
        }
    }

    /// The day written `YYYY-MM-DD`.
    pub fn parse(text: &str) -> Result<Self, Refusal> {
        let parts: Vec<u16> = text
            .split('-')
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| Refusal::BAD_DATE)?;
        let part = |n: u16| u8::try_from(n).map_err(|_| Refusal::BAD_DATE);
        match parts[..] {
            [year, month, day] => Self::new(year, part(month)?, part(day)?),
            _ => Err(Refusal::BAD_DATE),
        }
    }

    pub fn month(self) -> Month {
        self.month
    }

    pub fn day(self) -> u8 {
        self.day
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.month.year, self.month.month, self.day)
    }
}

impl Shape for Date {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::text("date"))
    }
}

impl Shape for OrgId {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::ID)
    }
}

impl Shape for UserId {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::ID)
    }
}

impl Shape for BookKind {
    fn schema() -> Schema {
        Schema::Words(BookKind::ALL.map(BookKind::as_str).to_vec())
    }
}
