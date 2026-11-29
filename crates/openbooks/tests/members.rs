use openbooks::Rule;
use openbooks_core::Role;
use serde_json::{Value, json};
use sqlx::PgPool;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

mod common;

use common::{audits, books, email, person};

use common::Log;

#[sqlx::test(migrations = false)]
async fn the_last_owner_cannot_be_removed_or_lowered(pool: PgPool) -> Res<()> {
    let (books, org) = books(pool.clone()).await?;
    let (ann, bob) = (email("ann@example.com")?, email("bob@example.com")?);
    let lowered = books.change_role(org, ann.clone(), Role::Accountant).await;
    assert!(common::broke(&lowered, Rule::LAST_OWNER, None), "{lowered:?}");
    assert!(common::broke(
        &books.remove_member(org, ann.clone()).await,
        Rule::LAST_OWNER,
        None
    ));
    books.add_member(org, bob.clone(), Role::Owner, None).await?;
    books.change_role(org, ann.clone(), Role::Accountant).await?;
    books.host().sign_in(person(2, "bob@example.com")?);
    assert!(common::broke(
        &books.remove_member(org, bob.clone()).await,
        Rule::LAST_OWNER,
        None
    ));
    books.remove_member(org, ann.clone()).await?;
    let left = books.members(org, None).await?.items;
    assert_eq!(
        left.iter().map(|m| (&m.email, m.role)).collect::<Vec<_>>(),
        [(&bob, Role::Owner)]
    );
    let actions = [
        "company.create",
        "member.add",
        "member.role",
        "member.join",
        "member.remove",
    ];
    assert_eq!(audits(&pool).await?, actions.map(str::to_owned));
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn members_come_a_page_at_a_time_and_the_cursor_reaches_the_last(pool: PgPool) -> Res<()> {
    let (books, org) = books(pool).await?;
    for n in 0..100 {
        books
            .add_member(org, email(&format!("m{n:03}@example.com"))?, Role::Viewer, None)
            .await?;
    }
    let first = books.members(org, None).await?;
    let last = first.items.last().map(|m| m.email.as_str().to_owned());
    assert_eq!(
        (first.items.len(), &first.next, &last),
        (100, &last, &Some("m098@example.com".to_owned()))
    );
    let second = books.members(org, first.next).await?;
    let emails: Vec<&str> = second.items.iter().map(|m| m.email.as_str()).collect();
    assert_eq!((emails, second.next), (vec!["m099@example.com"], None));
    Ok(())
}

fn wes(role: &str, removed: bool) -> Value {
    json!({"email": "wes@example.com", "user_id": null, "role": role, "removed": removed})
}

#[sqlx::test(migrations = false)]
async fn every_member_write_leaves_exactly_one_audit_row(pool: PgPool) -> Res<()> {
    let (books, org) = books(pool).await?;
    for op in common::writes("members") {
        let log = Log::mark(&books, org).await?;
        let wes_address = email("wes@example.com")?;
        let (before, after) = match op.name() {
            "member.add" => {
                books.add_member(org, wes_address, Role::Staff, None).await?;
                (None, Some(wes("staff", false)))
            }
            "member.role" => {
                books.change_role(org, wes_address, Role::Viewer).await?;
                (Some(wes("staff", false)), Some(wes("viewer", false)))
            }
            "member.remove" => {
                books.remove_member(org, wes_address).await?;
                (Some(wes("viewer", false)), Some(wes("viewer", true)))
            }
            other => return Err(format!("{other} has no audit case").into()),
        };
        log.one_more(&books, org, op, "member:wes@example.com", before, after)
            .await?;
    }
    Ok(())
}
