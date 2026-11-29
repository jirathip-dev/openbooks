use openbooks_core::{Email, IdempotencyKey, OrgId, Role, Word};
use openbooks_db::members;
pub use openbooks_db::members::Member;
use openbooks_db::org;
use sqlx::PgConnection;

use crate::kernel::{PAGE, paged};
use crate::openapi::{Json, map, text};
use crate::{Area, Ask, Error, Host, Openbooks, Operation, Page, Reply, Rule, Work};

pub(super) const AREA: Area = Area::of(&[MEMBERS, ADD_MEMBER, CHANGE_ROLE, REMOVE_MEMBER]).serve(serve);

impl Rule {
    pub const ALREADY_MEMBER: Self = Self::new("{} is a member already");
    pub const NO_SUCH_MEMBER: Self = Self::new("{} is not a member");
    pub const LAST_OWNER: Self = Self::new("a company always has an owner: the last one stays");
}

fn serve(ask: Ask<'_>) -> Work<'_, Reply> {
    Box::pin(async move {
        if ask.tool != MEMBERS.name() {
            return Err(Error::NoSuchTool(ask.tool.to_owned()));
        }
        let (limit, after) = (i64::from(ask.rows()), ask.after()?);
        let rows = members::members(ask.db, ask.org, after.as_deref(), limit).await?;
        Ok(Reply::Rows(
            rows.iter().map(|m| (member(m), m.email.as_str().to_owned())).collect(),
        ))
    })
}
const MEMBERS: Operation = crate::read!("members", Word::Read, "Lists the company's members by email, a page at a time.", {
    after: Option<String> = "The cursor from the last page's next; absent for the first page.",
} -> Page<Member>);

const ADD_MEMBER: Operation = crate::closed!("member.add", Word::Own, "Adds a person by email with a role.", {
    email: Email = "The address they will sign in with.",
    role: Role = "The role they get.",
} -> ())
.creates();

const CHANGE_ROLE: Operation = crate::closed!("member.role", Word::Own, "Gives a member another role; the last owner stays one.", {
    email: Email = "The member's address.",
    role: Role = "Their new role.",
} -> ());

const REMOVE_MEMBER: Operation = crate::closed!("member.remove", Word::Own, "Takes a member off the list; the last owner stays.", {
    email: Email = "The member's address.",
} -> ());

impl<H: Host + 'static> Openbooks<H> {
    /// One page of the company's members by email, from just after the cursor `after`.
    pub async fn members(&self, org: OrgId, after: Option<String>) -> Result<Page<Member>, Error> {
        self.read(org, MEMBERS, move |db| {
            Box::pin(async move {
                let items = members::members(db, org, after.as_deref(), i64::from(PAGE) + 1).await?;
                Ok(paged(items, |m| m.email.as_str().to_owned()))
            })
        })
        .await
    }

    /// Adds a person by email with a role; sent again with its key, it adds them once.
    pub async fn add_member(
        &self,
        org: OrgId,
        email: Email,
        role: Role,
        key: Option<IdempotencyKey>,
    ) -> Result<(), Error> {
        let detail = format!("{} as {}", email.as_str(), role.as_str());
        let record = members::record(&email);
        self.write(org, ADD_MEMBER, record, detail, key, move |db| {
            Box::pin(async move {
                org::lock_org(db, org).await?;
                if members::add(db, org, &email, role).await? {
                    Ok(())
                } else {
                    Err(Rule::ALREADY_MEMBER.broken_by(email.as_str()))
                }
            })
        })
        .await
    }

    pub async fn change_role(&self, org: OrgId, email: Email, role: Role) -> Result<(), Error> {
        let detail = format!("{} to {}", email.as_str(), role.as_str());
        let record = members::record(&email);
        self.write(org, CHANGE_ROLE, record, detail, None, move |db| {
            Box::pin(async move {
                keep_an_owner(db, org, &email, role != Role::Owner).await?;
                Ok(members::set_role(db, org, &email, role).await?)
            })
        })
        .await
    }

    pub async fn remove_member(&self, org: OrgId, email: Email) -> Result<(), Error> {
        let detail = email.as_str().to_owned();
        let record = members::record(&email);
        self.write(org, REMOVE_MEMBER, record, detail, None, move |db| {
            Box::pin(async move {
                keep_an_owner(db, org, &email, true).await?;
                Ok(members::remove(db, org, &email).await?)
            })
        })
        .await
    }
}

fn member(m: &Member) -> Json {
    let json = map([("email", text(m.email.as_str())), ("role", text(m.role.as_str()))]);
    match m.user {
        Some(user) => json.with("user", Json::Num(user.get())),
        None => json,
    }
}

async fn keep_an_owner(db: &mut PgConnection, org: OrgId, email: &Email, leaves: bool) -> Result<(), Error> {
    org::lock_org(db, org).await?;
    let member = members::member_by_email(db, org, email).await?;
    let member = member.ok_or_else(|| Rule::NO_SUCH_MEMBER.broken_by(email.as_str()))?;
    if leaves && member.role == Role::Owner && members::owners(db, org).await? <= 1 {
        return Err(Rule::LAST_OWNER.broken());
    }
    Ok(())
}
