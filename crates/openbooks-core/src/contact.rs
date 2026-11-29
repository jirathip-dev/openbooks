use crate::{Refusal, Schema, Shape};

impl Refusal {
    pub const BAD_CONTACT_KIND: Self = Self::Rule("a contact is a customer, a supplier, both, or an employee");
}

/// What a contact is to the company: a customer, a supplier, both, or an employee, who is neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ContactKind {
    Customer,
    Supplier,
    CustomerAndSupplier,
    Employee,
}

impl ContactKind {
    pub const ALL: [Self; 4] = [
        Self::Customer,
        Self::Supplier,
        Self::CustomerAndSupplier,
        Self::Employee,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Customer => "customer",
            Self::Supplier => "supplier",
            Self::CustomerAndSupplier => "customer_and_supplier",
            Self::Employee => "employee",
        }
    }

    pub fn parse(text: &str) -> Result<Self, Refusal> {
        Self::ALL
            .into_iter()
            .find(|k| k.as_str() == text)
            .ok_or(Refusal::BAD_CONTACT_KIND)
    }
}

impl Shape for ContactKind {
    fn schema() -> Schema {
        Schema::Words(ContactKind::ALL.map(ContactKind::as_str).to_vec())
    }
}
