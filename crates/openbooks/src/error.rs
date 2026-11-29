use std::fmt;

use openbooks_core::{Refusal, Word};

/// Why the product did not do what a caller asked.
#[derive(Debug)]
pub enum Error {
    SignedOut,
    NotMember { name: String },
    Forbidden { word: Word },
    KeyReused,
    NoSuchPack(String),
    NoSuchTool(String),
    Broke { rule: Rule, subject: Option<String> },
    HookRefused(String),
    Refused(Refusal),
    Host(String),
    Database(sqlx::Error),
}

/// A rule an area keeps, as the sentence a caller reads; `{}` in it stands for what the request was about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule(&'static str);

impl Rule {
    pub const fn new(sentence: &'static str) -> Self {
        Self(sentence)
    }

    pub fn broken(self) -> Error {
        Error::Broke {
            rule: self,
            subject: None,
        }
    }

    pub fn broken_by(self, subject: impl fmt::Display) -> Error {
        Error::Broke {
            rule: self,
            subject: Some(subject.to_string()),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SignedOut => f.write_str("nobody is signed in"),
            Self::NotMember { name } => write!(f, "{name} is not a member of this company"),
            Self::Forbidden { word } => write!(f, "this needs the {} permission", word.as_str()),
            Self::KeyReused => f.write_str("this idempotency key was sent with another request"),
            Self::NoSuchPack(name) => write!(f, "these books offer no pack {name:?}"),
            Self::NoSuchTool(name) => write!(f, "{name} is no tool offered here"),
            Self::Broke { rule, subject } => f.write_str(&rule.0.replace("{}", subject.as_deref().unwrap_or_default())),
            Self::HookRefused(why) => write!(f, "the host refused the change: {why}"),
            Self::Refused(refusal) => refusal.fmt(f),
            Self::Host(why) => write!(f, "the host failed: {why}"),
            Self::Database(error) => write!(f, "the database failed: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl From<Refusal> for Error {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}
