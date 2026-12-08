use crate::{Refusal, Scalar, Schema, Shape};

impl Refusal {
    pub const BAD_TAG: Self = Self::Rule("a file's tag is one of the fixed list");
    pub const CLOSED_FILE: Self = Self::Rule("a filed return, a personal paper or other is closed: it is never read");
    pub const BAD_CHECK: Self = Self::Rule("a file's check is unread, matches or differs");
}

/// A file kept on a record of the company.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileId(i64);
crate::id!(FileId);

impl Shape for FileId {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::ID)
    }
}

/// What a file is, as the person attaching it says: one of seven business papers, or a closed one that is never read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tag {
    Quotation,
    Order,
    Bill,
    TaxInvoice,
    Receipt,
    BankSlip,
    WithholdingCertificate,
    FiledReturn,
    PersonalPaper,
    Other,
}

impl Tag {
    pub const ALL: [Self; 10] = [
        Self::Quotation,
        Self::Order,
        Self::Bill,
        Self::TaxInvoice,
        Self::Receipt,
        Self::BankSlip,
        Self::WithholdingCertificate,
        Self::FiledReturn,
        Self::PersonalPaper,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quotation => "quotation",
            Self::Order => "order",
            Self::Bill => "bill",
            Self::TaxInvoice => "tax_invoice",
            Self::Receipt => "receipt",
            Self::BankSlip => "bank_slip",
            Self::WithholdingCertificate => "withholding_certificate",
            Self::FiledReturn => "filed_return",
            Self::PersonalPaper => "personal_paper",
            Self::Other => "other",
        }
    }

    pub fn parse(text: &str) -> Result<Self, Refusal> {
        Self::ALL
            .into_iter()
            .find(|t| t.as_str() == text)
            .ok_or(Refusal::BAD_TAG)
    }

    /// Whether the intake step may read it: a business paper, not a closed one.
    pub fn is_paper(self) -> bool {
        !matches!(self, Self::FiledReturn | Self::PersonalPaper | Self::Other)
    }
}

impl Shape for Tag {
    fn schema() -> Schema {
        Schema::Words(Tag::ALL.map(Tag::as_str).to_vec())
    }
}

/// A business paper's bytes, the one thing an extractor takes; a closed file never becomes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Readable {
    tag: Tag,
    name: String,
    bytes: Vec<u8>,
}

impl Readable {
    pub fn new(tag: Tag, name: String, bytes: Vec<u8>) -> Result<Self, Refusal> {
        if tag.is_paper() {
            Ok(Self { tag, name, bytes })
        } else {
            Err(Refusal::CLOSED_FILE)
        }
    }

    pub fn tag(&self) -> Tag {
        self.tag
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// How a file compares with its record: not read yet, or read and found to match or to differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Check {
    Unread,
    Matches,
    Differs,
}

impl Check {
    pub const ALL: [Self; 3] = [Self::Unread, Self::Matches, Self::Differs];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unread => "unread",
            Self::Matches => "matches",
            Self::Differs => "differs",
        }
    }

    pub fn parse(text: &str) -> Result<Self, Refusal> {
        Self::ALL
            .into_iter()
            .find(|c| c.as_str() == text)
            .ok_or(Refusal::BAD_CHECK)
    }
}

impl Shape for Check {
    fn schema() -> Schema {
        Schema::Words(Check::ALL.map(Check::as_str).to_vec())
    }
}

impl Shape for Vec<u8> {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::text("byte"))
    }
}
