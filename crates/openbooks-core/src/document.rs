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

    /// Whether the document may still be edited or previewed.
    pub fn can_edit(self) -> bool {
        matches!(self, Self::Draft)
    }

    /// Whether the document has reached a final state with no further transitions.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Void | Self::Discarded)
    }

    /// The next state after applying `action`, or none if the transition is refused.
    pub fn transition(self, action: DocumentAction) -> Option<Self> {
        match (self, action) {
            (Self::Draft, DocumentAction::Approve) => Some(Self::Approved),
            (Self::Draft, DocumentAction::Discard) => Some(Self::Discarded),
            (Self::Approved, DocumentAction::Void) => Some(Self::Void),
            _ => None,
        }
    }
}

/// A lifecycle action attempted on a document: approve, void or discard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DocumentAction {
    Approve,
    Void,
    Discard,
}

impl DocumentAction {
    pub const ALL: [Self; 3] = [Self::Approve, Self::Void, Self::Discard];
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

#[cfg(kani)]
mod proofs {
    use super::*;

    fn verify_single_step(state: DocumentState, action: DocumentAction) {
        let next = state.transition(action);
        assert_eq!(state.can_edit(), state == DocumentState::Draft);
        assert_eq!(
            state.is_terminal(),
            matches!(state, DocumentState::Void | DocumentState::Discarded)
        );
        if state.is_terminal() {
            assert_eq!(next, None);
        }
        if state == DocumentState::Draft && action == DocumentAction::Void {
            assert_eq!(next, None);
        }
        if state == DocumentState::Approved && action != DocumentAction::Void {
            assert_eq!(next, None);
        }
        if let Some(target) = next {
            assert_ne!(target, DocumentState::Draft);
            assert_ne!(target, state);
        }
    }

    #[kani::proof]
    #[kani::unwind(13)]
    fn document_lifecycle_and_sale_kind_laws() {
        let s_idx: u8 = kani::any();
        let a1_idx: u8 = kani::any();
        let a2_idx: u8 = kani::any();
        let a3_idx: u8 = kani::any();
        kani::assume(s_idx < 4 && a1_idx < 3 && a2_idx < 3 && a3_idx < 3);

        let state = DocumentState::ALL[usize::from(s_idx)];
        let a1 = DocumentAction::ALL[usize::from(a1_idx)];
        let a2 = DocumentAction::ALL[usize::from(a2_idx)];
        let a3 = DocumentAction::ALL[usize::from(a3_idx)];

        assert_eq!(DocumentState::parse(state.as_str()), Ok(state));
        verify_single_step(state, a1);

        if let Some(s1) = state.transition(a1)
            && let Some(s2) = s1.transition(a2)
        {
            assert_eq!(state, DocumentState::Draft);
            assert_eq!(s1, DocumentState::Approved);
            assert_eq!(s2, DocumentState::Void);
            assert!(s2.is_terminal());
            assert_eq!(s2.transition(a3), None);
        }

        let k_idx: u8 = kani::any();
        kani::assume(k_idx < 3);
        let kind = SaleKind::ALL[usize::from(k_idx)];
        assert_eq!(SaleKind::parse(kind.as_str()), Ok(kind));
        assert_eq!(kind.sign(), if kind == SaleKind::CreditNote { -1 } else { 1 });
    }
}
