use crate::{Refusal, Schema, Shape};

impl Refusal {
    pub const BAD_BOOK_KIND: Self = Self::Rule("a book is general, receipts, payments, purchases or sales");
}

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

impl Shape for BookKind {
    fn schema() -> Schema {
        Schema::Words(BookKind::ALL.map(BookKind::as_str).to_vec())
    }
}
