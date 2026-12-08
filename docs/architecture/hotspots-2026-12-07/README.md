## Summary

Decision: One file is on the list, and it is there because it was the core's catch-all: ids, dates, months, book kinds and the caller's keys all landed in it, so seven features edited the same file. It is cut into one file per concept. What stays is the rule for an id and the two ids every call carries, and that remainder is frozen, so the next type has to go to a file of its own. Every name stays where callers import it from today.

Slices: one PR that changes no behaviour and edits no test: four new files take the dates, the book kinds, the caller's keys and the project id; the existing script rewrites the module list; one config line and one rule line are added.

Open questions: none.

# hotspots: openbooks week of 2026-12-07 (#209)

Read this file, then `adr.md` (options, decision, consequences, the `.drover/arch.toml` lines) and `shapes.md`
(the layout, the files as they compile, who may call whom).

## Where it stands (staging 8985fc9)

`crates/openbooks-core/src/ids.rs` is 210 lines and holds five unrelated things. The last ADR named it as next in
line. Its seven PRs, and where each edit lands after the cut:

| PR | what it did to `ids.rs` | lands in, after |
|---|---|---|
| #88 | created it: the id rule, `OrgId`, `UserId`, `BookKind`, `Month` | `ids.rs`, `book.rs`, `date.rs` |
| #90 | added `ProjectId` | `project.rs` |
| #92 | added `IdempotencyKey` and `Origin` | `token.rs` |
| #94 | added `Date` | `date.rs` |
| #99 | changed the five kinds of `BookKind` | `book.rs` |
| #122 | wrote a `Date` as text | `date.rs` |
| #130 | read a `Date` from text | `date.rs` |

With this layout the busiest file, `date.rs`, would have had four PRs: the one that created the core, then three
on `Date`. The bar is five. No open branch touches the core's `src`, so nothing in flight has to be rebuilt.

## How it reads, after

A caller changes nothing. Every type is still a public item of the crate, because the generated `lib.rs` re-exports
each file:

```rust
use openbooks_core::{BookKind, Date, IdempotencyKey, OrgId, ProjectId, Refusal};

let org = OrgId::new(7)?;
assert_eq!(OrgId::new(0), Err(Refusal::BAD_ID));
let day = Date::parse("2026-12-07")?;
```

A new core type is a new file, or a few lines in the file of the concept it belongs to. It never goes in `ids.rs`.
An id is written out where it lives and takes its rule from the one place that states it:

```rust
/// A project whose costs and income are tracked apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectId(i64);
crate::id!(ProjectId);
```

That is the whole of `project.rs`. A later `ContactId` is the same four lines in `contact.rs`, beside `ContactKind`.
Then `sh ci/gen.sh` rewrites `lib.rs`. Nobody edits it by hand.

A PR that adds a line to `ids.rs` fails the arch check and is told to add a file instead.

## The slice

One PR on this issue. It moves 210 lines into five files and changes about a dozen of them.

1. Cut `ids.rs` as `shapes.md` lays out: `book.rs`, `date.rs`, `token.rs`, `project.rs` are new; `ids.rs` keeps
   the id rule, `OrgId` and `UserId`.
2. Each id and each key is declared as a plain `pub struct`; the two macros write only the `impl`. This is needed,
   not taste: see the trap below.
3. `id!` is exported to the crate (`pub(crate) use id;`) and names `$crate::Refusal`, so a file that calls it
   imports nothing.
4. Run `sh ci/gen.sh`. `lib.rs` gains four `mod` lines and four `pub use` lines.
5. Add the `frozen` entry to `.drover/arch.toml` and the rule line to `.drover/rules.md` (`adr.md`, last section).

No test file changes: the tests name the types through `openbooks_core::`, and those paths stay. The issue fits the
refactor playbook.

**The trap.** `ci/gen.sh` re-exports a file only when it has a line that starts with `pub `. Today the macros
declare the structs, so a file holding only `id!(ProjectId, "…");` has no such line: the script writes
`mod project;` without `pub use project::*;` and `ProjectId` is gone from the crate. Writing the struct out fixes
that without touching the script, and it makes every public type findable by `grep "pub struct"`.

## Proved by a run

The cut was made in a scratch copy of the core crate (outside the repo; no product code is in this branch):

```text
sh ci/gen.sh                                              exit 0, lib.rs lists 14 modules, all re-exported
cargo fmt --check                                         exit 0
cargo clippy -p openbooks-core --all-targets -- -D warnings   exit 0
cargo test -p openbooks-core                              exit 0, 11 passed, test files unchanged
```

The trap was reproduced the same way: with `project.rs` reduced to the macro call, `gen.sh` wrote one `project`
line, not two.

## Next in line, not converted here

- `date.rs` would have had four PRs: #88 for `Month`, then three on `Date` itself. That is one type growing, not a
  list; if it reaches the bar, `Month` moves to its own file first.
- `crates/openbooks-core/tests/core.rs` tests every core type in one file. It is `shared` under the 600-line cap
  (252 lines today), so it is off the list, but it is the same catch-all on the test side. A new type's tests
  belong in `tests/<concept>.rs`, as `tests/access.rs` and `tests/tax.rs` already do.
