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

impl Refusal {
    pub const BAD_SALE_KIND: Self = Self::Rule("a sales document is an invoice, credit note or debit note");
}

/// What a sales document does to what its customer owes: an invoice or debit note raises it, a credit note lowers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SaleKind {
    Invoice,
    CreditNote,
    DebitNote,
}

impl SaleKind {
    pub const ALL: [Self; 3] = [Self::Invoice, Self::CreditNote, Self::DebitNote];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invoice => "invoice",
            Self::CreditNote => "credit_note",
            Self::DebitNote => "debit_note",
        }
    }

    pub fn parse(text: &str) -> Result<Self, Refusal> {
        Self::ALL
            .into_iter()
            .find(|k| k.as_str() == text)
            .ok_or(Refusal::BAD_SALE_KIND)
    }

    /// The sign of what it posts to the customer's account: one for what raises it, minus one for what lowers it.
    pub fn sign(self) -> i64 {
        match self {
            Self::CreditNote => -1,
            Self::Invoice | Self::DebitNote => 1,
        }
    }
}

impl Shape for SaleKind {
    fn schema() -> Schema {
        Schema::Words(SaleKind::ALL.map(SaleKind::as_str).to_vec())
    }
}
