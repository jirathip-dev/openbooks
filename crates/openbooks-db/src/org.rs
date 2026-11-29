use openbooks_core::{Currency, OrgId};
use sqlx::{PgConnection, query, query_scalar};

use crate::audit::Record;
use crate::schema::refused;

/// The company's own row, as the audit log files it.
pub fn record() -> Record {
    Record::new(
        "company".to_owned(),
        "SELECT to_jsonb(o)::text FROM ledger.org o WHERE org_id = $1",
    )
}

pub async fn create_org(db: &mut PgConnection, name: &str, base: Currency, pack: &str) -> Result<OrgId, sqlx::Error> {
    let sql = "INSERT INTO ledger.org (name, base_currency, pack) VALUES ($1, $2, $3) RETURNING org_id";
    let id: i64 = query_scalar(sql)
        .bind(name)
        .bind(base.code())
        .bind(pack)
        .fetch_one(&mut *db)
        .await?;
    let org = OrgId::new(id).map_err(refused)?;
    crate::chart::add_project(db, org).await?;
    Ok(org)
}

/// The name of the pack the company keeps its books under, if there is such a company.
pub async fn org_pack(db: &mut PgConnection, org: OrgId) -> Result<Option<String>, sqlx::Error> {
    query_scalar("SELECT pack FROM ledger.org WHERE org_id = $1")
        .bind(org.get())
        .fetch_optional(db)
        .await
}

/// The code of the currency the company keeps its books in, if there is such a company.
pub async fn base_currency(db: &mut PgConnection, org: OrgId) -> Result<Option<String>, sqlx::Error> {
    query_scalar("SELECT base_currency FROM ledger.org WHERE org_id = $1")
        .bind(org.get())
        .fetch_optional(db)
        .await
}

/// Holds the company's row until the transaction ends, so member writes run one at a time; false if there is none.
pub async fn lock_org(db: &mut PgConnection, org: OrgId) -> Result<bool, sqlx::Error> {
    let found = query("SELECT 1 FROM ledger.org WHERE org_id = $1 FOR UPDATE")
        .bind(org.get())
        .fetch_optional(db)
        .await?;
    Ok(found.is_some())
}
