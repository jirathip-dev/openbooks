use std::fmt;

use crate::{Refusal, Scalar, Schema, Shape};

impl Refusal {
    pub const BAD_MONTH: Self = Self::Rule("a month is 1 to 12 in a year 1 to 9999");
    pub const BAD_DATE: Self = Self::Rule("a date is a day its month has, in a year 1 to 9999");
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

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

impl Shape for Month {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::text("month"))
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
