use crate::{Date, Refusal};

impl Refusal {
    pub const BAD_PERIOD: Self = Self::Rule("a period ends on or after its first day");
}

/// The days a read covers: from its first day, or the first entry when open, to its last day inclusive, or the last entry when open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Period {
    from: Option<Date>,
    to: Option<Date>,
}

impl Period {
    pub fn new(from: Option<Date>, to: Option<Date>) -> Result<Self, Refusal> {
        match (from, to) {
            (Some(from), Some(to)) if to < from => Err(Refusal::BAD_PERIOD),
            _ => Ok(Self { from, to }),
        }
    }

    pub fn from(self) -> Option<Date> {
        self.from
    }

    pub fn to(self) -> Option<Date> {
        self.to
    }
}
