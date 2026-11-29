use std::collections::BTreeSet;

use openbooks::testing::TestHost;
use openbooks::{Error, Member, Openbooks, Scope, SignedIn, Via};
use openbooks_core::{Currency, Origin, ProjectId, Role, UserId, Word};
use sqlx::{PgPool, query_scalar};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

mod common;

use common::{audits, books, email, person};

async fn rows(pool: &PgPool, table: &str) -> Res<i64> {
    Ok(query_scalar(&format!("SELECT count(*) FROM ledger.{table}"))
        .fetch_one(pool)
        .await?)
}

#[sqlx::test(migrations = false)]
async fn a_write_under_a_host_that_rolls_back_leaves_no_row(pool: PgPool) -> Res<()> {
    openbooks_db::schema::migrate(&pool).await?;
    let books = Openbooks::new(TestHost::new(pool.clone())).build();
    books.host().sign_in(person(1, "ann@example.com")?);
    books.host().roll_back(true);
    books
        .create_company("Acme", Currency::new("XTS", 2)?, "none", None)
        .await?;
    for table in ["org", "member", "audit", "event"] {
        assert_eq!(rows(&pool, table).await?, 0, "{table}");
    }
    books.host().roll_back(false);
    let org = books
        .create_company("Acme", Currency::new("XTS", 2)?, "none", None)
        .await?;
    books.host().roll_back(true);
    books
        .add_member(org, email("bob@example.com")?, Role::Staff, None)
        .await?;
    assert_eq!(
        (rows(&pool, "member").await?, audits(&pool).await?),
        (1, vec!["company.create".to_owned()])
    );
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn each_operation_is_declared_with_its_word_and_each_role_gets_what_its_words_allow(pool: PgPool) -> Res<()> {
    let (books, org) = books(pool).await?;
    for (n, role) in (2..).zip(Role::ALL) {
        let address = format!("member{n}@example.com");
        books.host().sign_in(person(1, "ann@example.com")?);
        books.add_member(org, email(&address)?, role, None).await?;
        books.host().sign_in(person(n, &address)?);
        let read = books.members(org, None).await.map(drop);
        let own = books
            .add_member(org, email(&format!("new{n}@example.com"))?, Role::Viewer, None)
            .await;
        for (outcome, word) in [(read, Word::Read), (own, Word::Own)] {
            match outcome {
                Ok(()) => assert!(role.allows(word), "{role:?} did {word:?}"),
                Err(Error::Forbidden { word: needed }) => assert!(!role.allows(word) && needed == word),
                Err(other) => return Err(other.into()),
            }
        }
    }
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_host_narrows_an_owner_as_an_assistant_or_to_projects_and_never_widens_a_viewer(pool: PgPool) -> Res<()> {
    let (books, org) = books(pool).await?;
    let ann = person(1, "ann@example.com")?;
    let projects = Scope::Projects(BTreeSet::from([ProjectId::new(7)?]));
    for narrowed in [
        SignedIn {
            via: Via::Assistant,
            ..ann.clone()
        },
        SignedIn {
            scope: projects.clone(),
            ..ann.clone()
        },
    ] {
        books.host().sign_in(narrowed);
        assert_eq!(books.members(org, None).await?.items.len(), 1);
        let added = books
            .add_member(org, email("bob@example.com")?, Role::Staff, None)
            .await;
        assert!(matches!(added, Err(Error::Forbidden { word: Word::Own })), "{added:?}");
    }
    assert!(projects.covers(ProjectId::new(7)?) && !projects.covers(ProjectId::new(8)?));
    books.host().sign_in(ann);
    books
        .add_member(org, email("vic@example.com")?, Role::Viewer, None)
        .await?;
    books.host().sign_in(SignedIn {
        via: Via::Host(Origin::new("payroll-sync")?),
        ..person(3, "vic@example.com")?
    });
    let added = books
        .add_member(org, email("eve@example.com")?, Role::Owner, None)
        .await;
    assert!(matches!(added, Err(Error::Forbidden { word: Word::Own })), "{added:?}");
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_signed_in_person_who_is_no_member_is_refused_by_name(pool: PgPool) -> Res<()> {
    let (books, org) = books(pool).await?;
    books.host().sign_in(person(9, "mallory@example.com")?);
    let refused = books.members(org, None).await.map(drop).map_err(|e| e.to_string());
    assert_eq!(
        refused,
        Err("mallory@example.com is not a member of this company".to_owned())
    );
    books.host().name(UserId::new(9)?, "Mallory Stone");
    let refused = books.members(org, None).await.map(drop).map_err(|e| e.to_string());
    assert_eq!(refused, Err("Mallory Stone is not a member of this company".to_owned()));
    books.host().sign_out();
    assert!(matches!(books.members(org, None).await, Err(Error::SignedOut)));
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn a_member_added_by_email_is_tied_to_their_user_id_at_first_sign_in(pool: PgPool) -> Res<()> {
    let (books, org) = books(pool.clone()).await?;
    books
        .add_member(org, email("Bob@Example.com")?, Role::Staff, None)
        .await?;
    let bob = |user| {
        Res::Ok(Member {
            email: email("bob@example.com")?,
            user,
            role: Role::Staff,
        })
    };
    assert!(books.members(org, None).await?.items.contains(&bob(None)?));
    books.host().sign_in(person(2, "bob@example.com")?);
    assert!(
        books
            .members(org, None)
            .await?
            .items
            .contains(&bob(Some(UserId::new(2)?))?)
    );
    books.members(org, None).await?;
    let actions = ["company.create", "member.add", "member.join"];
    assert_eq!(audits(&pool).await?, actions.map(str::to_owned));
    Ok(())
}
