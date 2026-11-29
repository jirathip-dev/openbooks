use openbooks::testing::{TestHost, TestPack};
use openbooks::{Openbooks, SignedIn};
use openbooks_core::{Currency, Email, OrgId, UserId};
use sqlx::PgPool;

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

pub fn person(user: i64, address: &str) -> Res<SignedIn> {
    Ok(SignedIn::person(UserId::new(user)?, Email::new(address)?))
}

pub async fn books(pool: &PgPool, pack: &str) -> Res<(Openbooks<TestHost>, OrgId)> {
    let books = Openbooks::new(TestHost::new(pool.clone()))
        .pack(TestPack::default())
        .build();
    books.migrate(pool).await?;
    books.host().sign_in(person(1, "ann@example.com")?);
    let org = books
        .create_company("Acme", Currency::new("XTS", 2)?, pack, None)
        .await?;
    Ok((books, org))
}
