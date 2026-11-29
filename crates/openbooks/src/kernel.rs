use std::collections::BTreeMap;
use std::sync::Arc;

use openbooks_core::{Currency, IdempotencyKey, OrgId, Refusal, Role};
use openbooks_db::audit::{self, Audit, Record};
use openbooks_db::events::{self, Claim};
use openbooks_db::members::{self, Member};
use openbooks_db::org;
use openbooks_db::schema::{self, SchemaError};
use sqlx::{PgConnection, PgPool};

use crate::{BOOKS, Error, Hooks, Host, NoPack, Operation, Pack, Page, Rule, SignedIn, Tools, Work};

pub(crate) type Packs = Arc<BTreeMap<&'static str, Arc<dyn Pack>>>;

pub(crate) const PAGE: u16 = 100;

impl Rule {
    pub const NO_SUCH_ACCOUNT: Self = Self::new("the chart has no account {}");
    pub const SYNCED: Self = Self::new("{} is kept in step by the host: it is read-only here");
    pub const CODE_TAKEN: Self = Self::new("another one has the code {} already");
}

/// The books, embedded in a host.
pub struct Openbooks<H> {
    host: Arc<H>,
    hooks: Arc<dyn Hooks>,
    pub(crate) tools: Arc<Tools>,
    pub(crate) packs: Packs,
}

/// Sets up the books for a host and its hooks; `build` hands them over.
pub struct Builder<H> {
    host: H,
    hooks: Arc<dyn Hooks>,
    tools: Tools,
    packs: BTreeMap<&'static str, Arc<dyn Pack>>,
}

impl<H: Host + 'static> Builder<H> {
    #[must_use]
    pub fn hooks(self, hooks: impl Hooks + 'static) -> Self {
        Self {
            hooks: Arc::new(hooks),
            ..self
        }
    }

    /// Replaces the tools built from `BOOKS` alone, as with a pack's mount or another switch.
    #[must_use]
    pub fn tools(self, tools: Tools) -> Self {
        Self { tools, ..self }
    }

    /// Offers a pack by its name to the companies of these books; `none` is offered already.
    #[must_use]
    pub fn pack(mut self, pack: impl Pack + 'static) -> Self {
        self.packs.insert(pack.name(), Arc::new(pack));
        self
    }

    pub fn build(self) -> Openbooks<H> {
        Openbooks {
            host: Arc::new(self.host),
            hooks: self.hooks,
            tools: Arc::new(self.tools),
            packs: Arc::new(self.packs),
        }
    }
}

impl<H: Host + 'static> Openbooks<H> {
    #[expect(
        clippy::new_ret_no_self,
        reason = "the books are built: Openbooks::new(host).build()"
    )]
    pub fn new(host: H) -> Builder<H> {
        let none: Arc<dyn Pack> = Arc::new(NoPack);
        Builder {
            host,
            hooks: Arc::new(()),
            tools: Tools::new(&[BOOKS]),
            packs: BTreeMap::from([(none.name(), none)]),
        }
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    /// Applies the core's migrations, then each offered pack's in its own schema.
    pub async fn migrate(&self, pool: &PgPool) -> Result<(), SchemaError> {
        schema::migrate(pool).await?;
        for pack in self.packs.values() {
            schema::migrate_pack(pool, pack.name(), pack.migrations()).await?;
        }
        Ok(())
    }

    /// Opens a company under one offered pack with the person signed in as its first Owner; sent again with its key, it opens one.
    pub async fn create_company(
        &self,
        name: &str,
        base: Currency,
        pack: &str,
        key: Option<IdempotencyKey>,
    ) -> Result<OrgId, Error> {
        let call = self.call()?;
        let pack = Arc::clone(self.packs.get(pack).ok_or_else(|| Error::NoSuchPack(pack.to_owned()))?);
        let (name, request) = (name.to_owned(), format!("company.create {base} {} {name}", pack.name()));
        let org = self
            .host
            .transact(move |db| {
                Box::pin(async move {
                    if let Some(org) = call.replay(db, key.as_ref(), &request).await? {
                        return Ok(org);
                    }
                    let org = org::create_org(db, &name, base, pack.name()).await?;
                    for area in BOOKS.areas {
                        area.open_for(db, org, pack.as_ref()).await?;
                    }
                    members::add(db, org, &call.signed.email, Role::Owner).await?;
                    members::tie(db, org, &call.signed.email, call.signed.user).await?;
                    call.record(db, org, "company.create", &name, &org::record(), None)
                        .await?;
                    call.remember(db, key.as_ref(), org.store()).await?;
                    Ok(org)
                })
            })
            .await?;
        self.deliver(org).await.ok();
        Ok(org)
    }

    /// Hands the company's undelivered events to `after_commit` in order; a failed one waits, with those after it, for the next call.
    pub async fn deliver(&self, org: OrgId) -> Result<(), Error> {
        let (hooks, packs) = (Arc::clone(&self.hooks), Arc::clone(&self.packs));
        let failed = self
            .host
            .transact(move |db| {
                Box::pin(async move {
                    let pending = events::pending(db, org).await?;
                    if pending.is_empty() {
                        return Ok(None);
                    }
                    let pack = pack_of(&packs, db, org).await?;
                    for event in pending {
                        let delivered = match pack.after_commit(&event).await {
                            Ok(()) => hooks.after_commit(&event).await,
                            Err(error) => Err(error),
                        };
                        if let Err(error) = delivered {
                            return Ok(Some(error));
                        }
                        events::delivered(db, org, event.id).await?;
                    }
                    Ok(None)
                })
            })
            .await?;
        failed.map_or(Ok(()), Err)
    }

    pub(crate) fn call(&self) -> Result<Call<H>, Error> {
        Ok(Call {
            host: Arc::clone(&self.host),
            hooks: Arc::clone(&self.hooks),
            packs: Arc::clone(&self.packs),
            signed: self.host.who().ok_or(Error::SignedOut)?,
        })
    }

    pub(crate) async fn read<T, F>(&self, org: OrgId, op: Operation, work: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'c> FnOnce(&'c mut PgConnection) -> Work<'c, T> + Send + 'static,
    {
        let call = self.call()?;
        let out = self
            .host
            .transact(move |db| {
                Box::pin(async move {
                    call.admit(db, org, op).await?;
                    work(&mut *db).await
                })
            })
            .await?;
        self.deliver(org).await.ok();
        Ok(out)
    }

    pub(crate) async fn write<T, F>(
        &self,
        org: OrgId,
        op: Operation,
        record: Record,
        detail: String,
        key: Option<IdempotencyKey>,
        work: F,
    ) -> Result<T, Error>
    where
        T: Answer + Send + 'static,
        F: for<'c> FnOnce(&'c mut PgConnection) -> Work<'c, T> + Send + 'static,
    {
        let call = self.call()?;
        let request = format!("{} {} {detail}", op.name(), org.get());
        let out = self
            .host
            .transact(move |db| {
                Box::pin(async move {
                    call.admit(db, org, op).await?;
                    if let Some(out) = call.replay(db, key.as_ref(), &request).await? {
                        return Ok(out);
                    }
                    org::lock_org(db, org).await?;
                    let before = audit::snapshot(db, org, &record).await?;
                    let out = work(&mut *db).await?;
                    call.record(db, org, op.name(), &detail, &record, before).await?;
                    call.remember(db, key.as_ref(), out.store()).await?;
                    Ok(out)
                })
            })
            .await?;
        self.deliver(org).await.ok();
        Ok(out)
    }
}

pub(crate) fn paged<T>(mut items: Vec<T>, cursor: impl Fn(&T) -> String) -> Page<T> {
    let more = items.len() > usize::from(PAGE);
    items.truncate(usize::from(PAGE));
    let next = more.then(|| items.last().map(cursor)).flatten();
    Page { items, next }
}

pub(crate) trait Answer: Sized {
    fn store(&self) -> Option<String>;

    fn load(stored: Option<&str>) -> Result<Self, Error>;
}

impl Answer for () {
    fn store(&self) -> Option<String> {
        None
    }

    fn load(_: Option<&str>) -> Result<Self, Error> {
        Ok(())
    }
}

impl Answer for String {
    fn store(&self) -> Option<String> {
        Some(self.clone())
    }

    fn load(stored: Option<&str>) -> Result<Self, Error> {
        Ok(stored.unwrap_or_default().to_owned())
    }
}

impl Answer for OrgId {
    fn store(&self) -> Option<String> {
        Some(self.get().to_string())
    }

    fn load(stored: Option<&str>) -> Result<Self, Error> {
        let id = stored.and_then(|s| s.parse().ok()).ok_or(Refusal::BAD_ID)?;
        Ok(OrgId::new(id)?)
    }
}

pub(crate) struct Call<H> {
    host: Arc<H>,
    hooks: Arc<dyn Hooks>,
    packs: Packs,
    pub(crate) signed: SignedIn,
}

impl<H: Host> Call<H> {
    async fn admit(&self, db: &mut PgConnection, org: OrgId, op: Operation) -> Result<(), Error> {
        let member = self.caller(db, org).await?;
        if member.role.allows(op.word()) && self.signed.keeps(op.word()) {
            Ok(())
        } else {
            Err(Error::Forbidden { word: op.word() })
        }
    }

    async fn caller(&self, db: &mut PgConnection, org: OrgId) -> Result<Member, Error> {
        let signed = &self.signed;
        if let Some(member) = members::member_by_user(db, org, signed.user).await? {
            return Ok(member);
        }
        let record = members::record(&signed.email);
        let before = audit::snapshot(db, org, &record).await?;
        if let Some(member) = members::tie(db, org, &signed.email, signed.user).await? {
            let detail = signed.email.as_str();
            self.record(db, org, "member.join", detail, &record, before).await?;
            return Ok(member);
        }
        let name = self.host.names(&[signed.user]).remove(&signed.user);
        Err(Error::NotMember {
            name: name.unwrap_or_else(|| signed.email.as_str().to_owned()),
        })
    }

    async fn replay<T: Answer>(
        &self,
        db: &mut PgConnection,
        key: Option<&IdempotencyKey>,
        request: &str,
    ) -> Result<Option<T>, Error> {
        let Some(key) = key else { return Ok(None) };
        match events::claim(db, self.signed.user, key, request).await? {
            Claim::New => Ok(None),
            Claim::Answered(answer) => T::load(answer.as_deref()).map(Some),
            Claim::Reused => Err(Error::KeyReused),
        }
    }

    async fn remember(
        &self,
        db: &mut PgConnection,
        key: Option<&IdempotencyKey>,
        out: Option<String>,
    ) -> Result<(), Error> {
        let Some(key) = key else { return Ok(()) };
        Ok(events::answer(db, self.signed.user, key, out.as_deref()).await?)
    }

    async fn record(
        &self,
        db: &mut PgConnection,
        org: OrgId,
        action: &str,
        detail: &str,
        record: &Record,
        before: Option<String>,
    ) -> Result<(), Error> {
        org::lock_org(db, org).await?;
        let id = self.host.new_id();
        let row = Audit {
            id: &id,
            at: self.host.now(),
            user: self.signed.user,
            via: self.signed.via.as_str(),
            action,
            detail,
            record,
            before: before.as_deref(),
        };
        audit::write(db, org, row).await?;
        let event = events::write(db, org, &id, action, detail, self.signed.via.origin()).await?;
        self.hooks.before_commit(db, &event).await?;
        pack_of(&self.packs, db, org).await?.before_commit(db, &event).await
    }
}

pub(crate) async fn pack_of(packs: &Packs, db: &mut PgConnection, org: OrgId) -> Result<Arc<dyn Pack>, Error> {
    let name = org::org_pack(db, org).await?.ok_or(Refusal::BAD_ID)?;
    packs.get(name.as_str()).cloned().ok_or(Error::NoSuchPack(name))
}
