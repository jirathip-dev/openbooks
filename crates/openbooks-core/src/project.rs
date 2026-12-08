/// A project whose costs and income are tracked apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectId(i64);
crate::id!(ProjectId);
