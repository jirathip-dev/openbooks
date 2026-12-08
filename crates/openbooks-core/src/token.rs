use crate::Refusal;

impl Refusal {
    pub const BAD_KEY: Self = Self::Rule("an idempotency key is 1 to 255 visible characters");
    pub const BAD_ORIGIN: Self = Self::Rule("an origin is 1 to 255 visible characters");
}

macro_rules! token {
    ($name:ident, $refusal:ident) => {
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

/// The caller's key for one create: sent again, it gets the first answer.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IdempotencyKey(String);
token!(IdempotencyKey, BAD_KEY);

/// The host's own reference for a change its code made, so it knows its own events.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Origin(String);
token!(Origin, BAD_ORIGIN);
