use crate::{Refusal, Scalar, Schema, Shape};

impl Refusal {
    pub const BAD_ID: Self = Self::Rule("an id is above zero");
}

macro_rules! id {
    ($name:ident) => {
        impl $name {
            pub fn new(value: i64) -> Result<Self, $crate::Refusal> {
                if value > 0 {
                    Ok(Self(value))
                } else {
                    Err($crate::Refusal::BAD_ID)
                }
            }

            pub fn get(self) -> i64 {
                self.0
            }
        }
    };
}
pub(crate) use id;

/// An organisation that keeps a set of books.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrgId(i64);
id!(OrgId);

/// A person who signs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UserId(i64);
id!(UserId);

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
