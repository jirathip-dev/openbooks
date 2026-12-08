# Shapes: the core's `src` after the cut

Every block below compiled and passed in the scratch run `README.md` reports. Nothing here adds state, so there is
no statechart: each type is a checked value, built once by `new` or `parse` and never changed.

## The layout

```text
crates/openbooks-core/src/
  ids.rs      frozen  the id rule (Refusal::BAD_ID, id!), OrgId, UserId and their wire shape      46 lines
  project.rs  new     ProjectId                                                                    4
  book.rs     new     BookKind, Refusal::BAD_BOOK_KIND, its wire shape                            48
  token.rs    new     IdempotencyKey, Origin, Refusal::BAD_KEY, Refusal::BAD_ORIGIN, token!       34
  date.rs     new     Month, Date, Refusal::BAD_MONTH, Refusal::BAD_DATE, Date's text and shape   92
  lib.rs      generated: four more `mod` lines, four more `pub use` lines
  access.rs chart.rs contact.rs money.rs period.rs refusal.rs scale.rs shape.rs tax.rs   untouched
```

| item today in `ids.rs` | file after | changed lines |
|---|---|---|
| `Refusal::BAD_ID`, `id!` | `ids.rs` | the macro: see below |
| `OrgId`, `UserId`, `impl Shape` for both | `ids.rs` | struct written out |
| `ProjectId` | `project.rs` | struct written out |
| `BookKind`, `Refusal::BAD_BOOK_KIND`, `impl Shape for BookKind` | `book.rs` | none |
| `IdempotencyKey`, `Origin`, `Refusal::BAD_KEY`, `Refusal::BAD_ORIGIN`, `token!` | `token.rs` | structs written out |
| `Month`, `Date`, `Refusal::BAD_MONTH`, `Refusal::BAD_DATE`, `Display` and `Shape` for `Date` | `date.rs` | none |

`Month` and `Date` share a file because they are one concept and `Date` reads `Month`'s private fields when it
writes itself as text. A refusal moves with the type that raises it; every sentence stays as it is.

## `ids.rs`, whole, as it is frozen

```rust
use crate::{Refusal, Scalar, Schema, Shape};

impl Refusal {
    pub const BAD_ID: Self = Self::Rule("an id is above zero");
}

macro_rules! id {
    ($name:ident) => {
        impl $name {
            pub fn new(value: i64) -> Result<Self, $crate::Refusal> {
                if value > 0 {
                    Ok(Self(value))
                } else {
                    Err($crate::Refusal::BAD_ID)
                }
            }

            pub fn get(self) -> i64 {
                self.0
            }
        }
    };
}
pub(crate) use id;

/// An organisation that keeps a set of books.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrgId(i64);
id!(OrgId);

/// A person who signs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UserId(i64);
id!(UserId);

impl Shape for OrgId {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::ID)
    }
}

impl Shape for UserId {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::ID)
    }
}
```

What changed against today: the macro takes the name only and writes only the `impl`; it names `$crate::Refusal`;
`pub(crate) use id;` makes it `crate::id!` from any file, whatever the order of the `mod` lines. The doc line and
the derives sit on the struct, where a reader looks for them.

## An id in its own file: `project.rs`, whole

```rust
/// A project whose costs and income are tracked apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectId(i64);
crate::id!(ProjectId);
```

`ProjectId` has no `impl Shape` today and gains none here: no behaviour changes. An id that goes over the wire adds
the five-line `impl Shape` in its own file, as `OrgId` does.

## `token.rs`: the macro stays private to the file

```rust
use crate::Refusal;

impl Refusal {
    pub const BAD_KEY: Self = Self::Rule("an idempotency key is 1 to 255 visible characters");
    pub const BAD_ORIGIN: Self = Self::Rule("an origin is 1 to 255 visible characters");
}

macro_rules! token {
    ($name:ident, $refusal:ident) => {
        impl $name {
            pub fn new(value: &str) -> Result<Self, Refusal> { /* as today */ }
            pub fn as_str(&self) -> &str { /* as today */ }
        }
    };
}

/// The caller's key for one create: sent again, it gets the first answer.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IdempotencyKey(String);
token!(IdempotencyKey, BAD_KEY);

/// The host's own reference for a change its code made, so it knows its own events.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Origin(String);
token!(Origin, BAD_ORIGIN);
```

`token!` is not exported: both of its users are in this file. A third kind of caller's key goes here too.

## `book.rs` and `date.rs`

Moved as they are, each under its own imports and its own `impl Refusal` block:

```rust
use crate::{Refusal, Schema, Shape};

impl Refusal {
    pub const BAD_BOOK_KIND: Self = Self::Rule("a book is general, receipts, payments, purchases or sales");
}
```

```rust
use std::fmt;

use crate::{Refusal, Scalar, Schema, Shape};

impl Refusal {
    pub const BAD_MONTH: Self = Self::Rule("a month is 1 to 12 in a year 1 to 9999");
    pub const BAD_DATE: Self = Self::Rule("a date is a day its month has, in a year 1 to 9999");
}
```

## The generated `lib.rs`

`sh ci/gen.sh` writes it; the diff is eight added lines and nothing else:

```text
+mod book;        +pub use book::*;
+mod date;        +pub use date::*;
+mod project;     +pub use project::*;
+mod token;       +pub use token::*;
```

The script re-exports a file only if it has a line starting with `pub `. Each new file has one, because each
declares its struct or enum itself (`adr.md`, D2).

## Who may call whom

The four layers and the pack rule in `arch.toml` do not change. Inside the core, the rule the last ADR set holds
and now reads one file per concept:

```text
project.rs, a later <concept>.rs  ──►  crate::id! (ids.rs), refusal.rs, shape.rs
book.rs, date.rs, token.rs        ──►  refusal.rs, shape.rs
ids.rs                            ──►  refusal.rs, shape.rs, and no domain type
every other crate and pack        ──►  openbooks_core::<Type>, never a module path (the modules are private)
```

- A core file holds one concept with all it says about itself: its checks, its refusals, its wire shape.
- `ids.rs` knows no concept. It states what an id is and holds the two ids every call carries.
- A file reaches another file's type through the crate root (`crate::Month`), as the core does everywhere today.
