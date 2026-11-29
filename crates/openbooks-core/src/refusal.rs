use std::fmt;

use crate::Currency;

/// Why a core operation would not produce a value: two currencies that do not mix, or a rule's sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    CurrencyMismatch { left: Currency, right: Currency },
    Rule(&'static str),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CurrencyMismatch { left, right } => write!(f, "{left} and {right} do not mix without a rate"),
            Self::Rule(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Refusal {}
