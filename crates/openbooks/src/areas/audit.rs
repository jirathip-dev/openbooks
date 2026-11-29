use std::time::SystemTime;

use openbooks_core::{OrgId, Refusal, UserId, Word};
use openbooks_db::audit;
pub use openbooks_db::audit::{AuditRow, Filter, Record};

use crate::kernel::{PAGE, paged};
use crate::{Area, Error, Host, Openbooks, Operation, Page};

pub(super) const AREA: Area = Area::of(&[AUDIT]);

const AUDIT: Operation = crate::closed_read!("audit", Word::Approve, "Lists the company's audit rows, oldest first, a page at a time.", {
    record: Option<String> = "Only the rows on this record, by its key.",
    user: Option<UserId> = "Only the changes made for this person.",
    action: Option<String> = "Only this kind of change.",
    from: Option<SystemTime> = "Only the changes saved at or after this time.",
    until: Option<SystemTime> = "Only the changes saved before this time.",
    after: Option<String> = "The cursor from the last page's next; absent for the first page.",
} -> Page<AuditRow>);

impl<H: Host + 'static> Openbooks<H> {
    /// One page of the company's audit rows the filter keeps, from just after the cursor `after`; Owners and Accountants only.
    pub async fn audit(&self, org: OrgId, filter: Filter, after: Option<String>) -> Result<Page<AuditRow>, Error> {
        let after = after
            .map(|a| a.parse::<i64>())
            .transpose()
            .map_err(|_| Refusal::BAD_ID)?;
        self.read(org, AUDIT, move |db| {
            Box::pin(async move {
                let items = audit::list(db, org, &filter, after, i64::from(PAGE) + 1).await?;
                Ok(paged(items, |row| row.seq.to_string()))
            })
        })
        .await
    }
}
