use openbooks::{Error, Rule};

/// Whether the outcome is the rule broken about this subject.
pub fn broke<T>(out: &Result<T, Error>, rule: Rule, subject: Option<&str>) -> bool {
    matches!(out, Err(Error::Broke { rule: broken, subject: about }) if *broken == rule && about.as_deref() == subject)
}
