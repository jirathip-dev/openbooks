# Shapes: the layout, what the script writes, the types

Types are sketches for the impl lane: the names and fields are decided, the bodies are not.

## The layout, after all four slices

```text
ci/gen.sh                              writes the four generated lists

crates/openbooks-core/src/
  lib.rs                               generated
  refusal.rs                           frozen: Refusal, two shapes
  shape.rs                             new: Schema, Scalar, Field, Shape, Page, Never; Shape for the std types
  access.rs chart.rs ids.rs money.rs scale.rs tax.rs
                                       each: its types, their `impl Refusal { pub const … }`, their `impl Shape`

crates/openbooks-db/src/
  lib.rs                               generated
  schema.rs                            new: all of today's lib.rs (Migration, SchemaError, migrate, check, refused)
  org.rs                               new: create_org, org_pack, lock_org, the company's audit record
  members.rs                           members only; shared, 200 lines
  audit.rs chart.rs events.rs          each: its queries, `impl Shape` for its rows, its audit records

crates/openbooks/src/
  lib.rs                               generated
  areas.rs                             generated: the areas and BOOKS
  areas/assistant.rs                   the `tools` operation; Openbooks::tools, call_tool
  areas/audit.rs                       the `audit` operation; Openbooks::audit
  areas/chart.rs                       today's chart.rs
  areas/members.rs                     the member operations, rules and methods
  kernel.rs                            Openbooks, Builder, create_company, migrate, deliver, read, write, Call, Answer
  api.rs                               Kind, Operation, Area, Mount, the four macros; shared, 220 lines
  error.rs                             frozen: Error, Rule
  openapi.rs                           Json and the renderer; shared, 300 lines
  hooks.rs host.rs pack.rs testing.rs tools.rs      as today

crates/openbooks/tests/
  common/mod.rs                        person, email, books, writes, Log
  kernel.rs                            rollback, roles and words, narrowing, a non-member, the first sign-in
  audit.rs                             the log: filters, cursor, who may read it, the database's guards
  members.rs chart.rs …                one per area, named as the area, with its writes' audit rows
  api.rs events.rs packs.rs tools.rs   as today; api.rs writes surface/books/

surface/books/<area>.openapi.json      one per area; surface/books.openapi.json is gone
```

By the time slice 1 starts, #12, #16 and #17 have added `books.rs`, `contacts.rs` and `items.rs` beside `chart.rs`;
they move to `areas/` with it. An area that outgrows 600 lines keeps `areas/<name>.rs` and declares its own
submodules under `areas/<name>/`.

## What `ci/gen.sh` writes

Plain `sh` with `LC_ALL=C`, run from the repo root, no build, well under a second. It writes a file only when its
bytes change, writes nothing for a crate whose `src` is not there, and its output passes `cargo fmt --check` as it
is. `just gen` runs it first.

For the core and the app, from each `src/*.rs` but `lib.rs`, sorted: a `mod` line for every file, then a
`pub use` line for every file that has a line starting with `pub ` (a module with nothing public gets none: rustc
refuses an empty glob). `testing` is `pub mod testing;` with no glob; the script names it.

```rust
mod api;
mod areas;
mod error;
mod hooks;
mod host;
mod kernel;
mod openapi;
mod pack;
pub mod testing;
mod tools;

pub use api::*;
pub use areas::*;
pub use error::*;
pub use hooks::*;
pub use host::*;
pub use kernel::*;
pub use openapi::*;
pub use pack::*;
pub use tools::*;
```

For the database crate, `pub mod` for every file: its functions stay namespaced (`members::add`, `schema::migrate`).

```rust
pub mod audit;
pub mod chart;
pub mod events;
pub mod members;
pub mod org;
pub mod schema;
```

For the areas, `crates/openbooks/src/areas.rs` from `crates/openbooks/src/areas/*.rs`:

```rust
mod assistant;
mod audit;
mod chart;
mod members;

pub use audit::*;
pub use chart::*;
pub use members::*;

use crate::Mount;

/// Every area's operations, mounted under `books`.
#[rustfmt::skip]
pub const BOOKS: Mount = Mount {
    key: "books",
    areas: &[
        assistant::AREA.named("assistant"),
        audit::AREA.named("audit"),
        chart::AREA.named("chart"),
        members::AREA.named("members"),
    ],
};
```

Checked with the pinned toolchain (rustc 1.100.1, `-D warnings`, clippy pedantic, `cargo fmt --check`) on a scratch
crate of this form: two globs that both carry a `pub(super) AREA` do not clash, the glob re-exports pass clippy,
and an associated constant declared in an area file works as a `match` pattern.

The re-exports that `lib.rs` lists today move into the module that speaks the type: `Member` to
`areas/members.rs`, the chart rows to `areas/chart.rs`, `AuditRow`, `Filter` and `Record` to `areas/audit.rs`,
`Event` to `hooks.rs`, `Migration` to `pack.rs`.

Check for slice 1: the item list `.gatekeeper/surface.jq` prints for the three crates is the same before and
after, but for `use` lines, `Mount`, `Area` and the database crate's `schema::` and `org::` paths.

## Areas and mounts (slice 1, `api.rs`)

```rust
/// One area of a mount: its operations, the function that answers its tools and what it sets up when a company opens.
#[derive(Debug, Clone, Copy)]
pub struct Area {
    name: &'static str,
    operations: &'static [Operation],
    serve: Serve,
    open: Option<Open>,
}

/// What an area sets up for a new company, in the transaction that opens it.
pub type Open = for<'c> fn(&'c mut PgConnection, OrgId, &'c dyn Pack) -> Work<'c, ()>;

impl Area {
    /// An area with these operations, no tool to answer and nothing to set up.
    pub const fn of(operations: &'static [Operation]) -> Self;
    pub const fn serve(self, serve: Serve) -> Self;
    pub const fn open(self, open: Open) -> Self;
    pub const fn named(self, name: &'static str) -> Self;
    pub fn name(&self) -> &'static str;
    pub fn operations(&self) -> &'static [Operation];
}

/// The areas a host mounts under one key; `openapi` writes their document.
#[derive(Debug, Clone, Copy)]
pub struct Mount {
    pub key: &'static str,
    pub areas: &'static [Area],
}

impl Mount {
    pub fn operations(&self) -> impl Iterator<Item = &'static Operation>;
    pub fn openapi(&self) -> String;
}
```

- `Tools::new` pairs each operation with its own area's `serve`. An area's `serve` knows only its own tools.
- `open` replaces the kernel calling an area by name at company creation (#12's `books::open`): `create_company`
  runs each area's `open` in list order. If #12 has not landed when slice 1 is built, leave `open` out.
- A pack's mount is the same type: `Mount { key: "th", areas: &[Area::of(&[…]).serve(serve).named("tax")] }`.

## Rules (slice 2)

```rust
/// Why a core operation would not produce a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    CurrencyMismatch { left: Currency, right: Currency },
    Rule(&'static str),
}
```

Each core type declares its own in its file, `impl Refusal { pub const BAD_ID: Self = Self::Rule("an id is above
zero"); }`: the currency, overflow and weights ones in `money.rs`, the rate in `scale.rs`, the id, month, date,
key and origin in `ids.rs`, the role and email in `access.rs`, the tax code in `tax.rs`, the account type in
`chart.rs`. `Party(why)` becomes `Rule(why)`. A crate outside the core declares a plain constant (`BAD_TIME` in the
database crate's `audit.rs`).

```rust
/// Why the product did not do what a caller asked.
#[derive(Debug)]
pub enum Error {
    SignedOut,
    NotMember { name: String },
    Forbidden { word: Word },
    KeyReused,
    NoSuchPack(String),
    NoSuchTool(String),
    Broke { rule: Rule, subject: Option<String> },
    HookRefused(String),
    Refused(Refusal),
    Host(String),
    Database(sqlx::Error),
}

/// A rule an area keeps, as the sentence a caller reads; `{}` in it stands for what the request was about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule(&'static str);

impl Rule {
    pub const fn new(sentence: &'static str) -> Self;
    pub fn broken(self) -> Error;
    pub fn broken_by(self, subject: impl fmt::Display) -> Error;
}
```

`Broke` prints the sentence with the subject in place of `{}`. The twelve variants that leave `Error` become
constants with their sentences unchanged: three in `areas/members.rs` (`ALREADY_MEMBER`, `NO_SUCH_MEMBER`,
`LAST_OWNER`), nine in `areas/chart.rs`. A rule several areas keep (#12's `CodeTaken`) is declared once, in the
kernel module that makes the check. A pack declares a plain `const`.

With question 2, the audit record:

```rust
/// What an audit row is about: the key it is filed under and the query that reads its state as JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    key: String,
    state: &'static str,
    binds: Vec<Bind>,
}

/// A value a record's query takes after the company, which is always `$1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bind {
    Text(String),
    Whole(i16),
}

impl Record {
    pub fn new(key: String, state: &'static str) -> Self;
    pub fn text(self, value: &str) -> Self;
    pub fn whole(self, value: i16) -> Self;
    pub fn key(&self) -> &str;
}
```

Each table module makes its own, beside the query it snapshots with: `org::record()`, `members::record(&email)`,
`chart::account_record(code)`, `chart::terms_record(code)` and so on. Keys stay as they are (`member:<email>`,
`account:<code>`), so stored rows and filters are untouched. `audit::snapshot` runs `record.state` with the binds
and has no `match`.

## Wire shapes (slice 3, the core's `shape.rs`)

```rust
/// The shape of a value on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Schema {
    Nothing,
    Scalar(Scalar),
    Words(Vec<&'static str>),
    Object(Vec<Field>),
    Maybe(Box<Schema>),
    Page(Box<Schema>),
    Never(Box<Schema>),
}

/// One value as JSON Schema says it: its type, and the format, least value and decimal scale it has, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scalar {
    pub json: JsonType,
    pub format: Option<&'static str>,
    pub minimum: Option<i64>,
    pub scale: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonType {
    String,
    Integer,
    Boolean,
}

impl Scalar {
    pub const TEXT: Self;
    pub const FLAG: Self;
    pub const WHOLE: Self;
    pub const ID: Self;
    pub const INSTANT: Self;
    pub const fn text(format: &'static str) -> Self;
    pub const fn integer(format: &'static str, minimum: i64) -> Self;
    pub const fn scaled(self, scale: i64) -> Self;
}
```

| today | after | declared in |
|---|---|---|
| `Schema::Text`, `Flag`, `Whole`, `Id`, `Instant` | `Schema::Scalar(Scalar::TEXT)` … | `shape.rs`, with `Shape` for `String`, `bool`, `u16`, `i64`, `SystemTime`, `()`, `Option<T>` |
| `Schema::Day` | `Schema::Scalar(Scalar::text("date"))` | `ids.rs`, in `impl Shape for Date` |
| `Schema::Email` | `Schema::Scalar(Scalar::text("email"))` | `access.rs`, in `impl Shape for Email` |
| #17's `Schema::Quantity` | `Schema::Scalar(Scalar::integer("int64", 0).scaled(Quantity::SCALE))` | `scale.rs` |
| `impl Shape for Member`, `AuditRow`, `Account` … | unchanged | the database crate, beside each row |

`Field`, `Shape`, `Page<T>` and `Never<T>` move as they are. `openapi.rs` writes a scalar from its four fields
(`type`, `format`, `minimum`, `x-openbooks-scale`) in one arm; `tools.rs` has one arm for it. The API documents do
not change by a byte in this slice.

## Tests and documents (slice 4)

`tests/common/mod.rs`, on top of what #12 puts there:

```rust
/// The writes an area declares, in its order.
pub fn writes(area: &str) -> Vec<&'static Operation>;

/// The company's audit log at one moment, to check what one write adds.
pub struct Log(usize);

impl Log {
    pub async fn mark(books: &Openbooks<TestHost>, org: OrgId) -> Res<Self>;
    /// Fails unless the log grew by exactly one row, for this operation, on this record, with this state before and after.
    pub async fn one_more(self, books: &Openbooks<TestHost>, org: OrgId, op: &Operation, record: &str, before: Option<Value>, after: Option<Value>) -> Res<()>;
}
```

- The rows the kernel writes itself (`company.create`, `member.join`) are checked in `tests/audit.rs`.
- `tests/api.rs` keeps the shape check on the whole `BOOKS` document, writes `surface/books/<area>.openapi.json`
  for each area (`Mount { key: BOOKS.key, areas: slice::from_ref(area) }.openapi()`), fails when one was stale or
  when the folder holds a file no area owns, and fails an area with a write and no `tests/<area>.rs`.
- `tests/schema.rs` compares `check()`'s missing list on an empty database with `migrations()`' versions.
- With question 1, a migration's file and its `schema_version` row carry its issue's number. Nothing can check an
  issue number from inside the repo; the fresh-database test fails two files with one number, as it does today.
