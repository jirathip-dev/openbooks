use crate::{Refusal, Scalar, Schema, Shape};

impl Refusal {
    pub const BAD_DOCUMENT_STATE: Self = Self::Rule("a document is draft, approved, void or discarded");
}

/// A document the company keeps: a draft, or one approved under its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DocumentId(i64);
crate::id!(DocumentId);

impl Shape for DocumentId {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::ID)
    }
}

/// Where a document is in its life: a draft, approved under its number, void after approval, or discarded as a draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DocumentState {
    Draft,
    Approved,
    Void,
    Discarded,
}

impl DocumentState {
    pub const ALL: [Self; 4] = [Self::Draft, Self::Approved, Self::Void, Self::Discarded];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Approved => "approved",
            Self::Void => "void",
            Self::Discarded => "discarded",
        }
    }

    pub fn parse(text: &str) -> Result<Self, Refusal> {
        Self::ALL
            .into_iter()
            .find(|s| s.as_str() == text)
            .ok_or(Refusal::BAD_DOCUMENT_STATE)
    }
}

impl Shape for DocumentState {
    fn schema() -> Schema {
        Schema::Words(DocumentState::ALL.map(DocumentState::as_str).to_vec())
    }
}
