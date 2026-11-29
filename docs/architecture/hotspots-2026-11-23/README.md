## Summary

Decision: Every feature so far edited the same twelve files, because each crate keeps its lists in one place: the modules, the operations, the errors, the wire shapes, the test of every write and the one API document. Each list is split so that a feature's entries live in the feature's own files. A small script writes the module lists from the folders, each area carries its own operations, rules, tests and API document, and what is left of the shared files is frozen or capped.

Slices: four PRs, one after the other, none changing behaviour: (1) the module lists and one file per area; (2) errors declared beside the code that raises them; (3) wire shapes declared beside their types; (4) tests and the API document per area.

Open questions: (1) The three open PRs (#12, #16, #17) each add a migration numbered 0007. Number a migration by its issue (recommended), or keep the next free number and renumber on every collision? (2) Also open the audit record list, which is not on this week's list but which all three open PRs add to (recommended)? (3) Hold #13 and #18 until the four slices land (recommended), or let them run alongside?

# hotspots: openbooks week of 2026-11-23 (#102)

Read this file, then `adr.md` (options, decision, consequences, the `.drover/arch.toml` lines), `shapes.md` (the
layout, the types, what the script writes) and `boundaries.md` (who may call whom, and the one statechart).

## Where it stands (staging 4c715da)

The repo is three days old: the 14-day window is its whole life, and every count includes the PR that created the
file. Twelve PRs merged; three more are open (#12, #16, #17) and they edit seven, eight and eleven of these files.

| file | PRs | predicted conflicts | what the PRs did | ending |
|---|---|---|---|---|
| `crates/openbooks/src/lib.rs` | 7 | 5 | a `mod` line and a `pub use` line per feature | written by a script |
| `crates/openbooks/src/members.rs` | 7 | 11 | holds the `BOOKS` list of every operation and the chain that serves them, the path every write takes, and the member operations | gone: `kernel.rs` and one file per area |
| `crates/openbooks/tests/members.rs` | 7 | 2 | two tests walk every operation: a literal word per operation, a driver per write | one test file per area; shared |
| `crates/openbooks-core/src/refusal.rs` | 6 | 3 | a variant and its sentence per new core type, appended at the end | frozen at two shapes; each type declares its own |
| `crates/openbooks-db/src/lib.rs` | 6 | 0 | a `pub mod` line per table module, above the migrate code | written by a script; the code moves to `schema.rs` |
| `crates/openbooks-db/tests/schema.rs` | 6 | 0 | the literal `[1, 2, 3, 4, 5, 6]` grew by one per migration | read from the migrations; shared |
| `crates/openbooks-core/src/lib.rs` | 5 | 1 | a `mod` line and a `pub use` line per type module | written by a script |
| `crates/openbooks-db/src/members.rs` | 5 | 0 | the company's own queries (create, lock, pack) sit in it, so audit, packs and chart each edited it | `org.rs` takes them; shared, 200 lines |
| `crates/openbooks/src/api.rs` | 5 | 0 | an `impl Shape` per wire type and a `Schema` variant per kind of scalar | shapes move beside their types; shared, 220 lines |
| `crates/openbooks/src/error.rs` | 5 | 3 | a variant and its sentence per rule of an area | frozen; a rule is declared in its area |
| `crates/openbooks/src/openapi.rs` | 5 | 0 | a `match` arm per `Schema` variant | one arm for every scalar; shared, 300 lines |
| `surface/books.openapi.json` | 5 | 8 | one document for all operations, rewritten whole by a test | gone: one document per area |

`members.rs` and the API document are the real ones: 19 of the 33 predicted conflicts. Both are one list that every
area appends to.

## How a new area reads, after

A new area (say contacts, #16) is new files only. It edits none of the twelve.

```text
migrations/0016_contacts.sql                 its tables
crates/openbooks-core/src/contact.rs         its value types, with their refusals and wire shapes
crates/openbooks-db/src/contacts.rs          its queries, its rows' wire shapes, its audit records
crates/openbooks/src/areas/contacts.rs       its operations, rules and methods
crates/openbooks/tests/contacts.rs           its tests, with the audit row of each of its writes
surface/books/contacts.openapi.json          its API document; the test writes it
```

Then `sh ci/gen.sh` rewrites the three module lists and the area list. Nobody edits those by hand.

The area file declares its operations, its rules and its methods, and hands the kernel one value (`members::record`
is the audit record of question 2; without it the line reads `Record::Member(email.clone())` as today):

```rust
pub use openbooks_db::members::Member;

pub(super) const AREA: Area = Area::of(&[MEMBERS, ADD_MEMBER, CHANGE_ROLE, REMOVE_MEMBER]).serve(serve);

const REMOVE_MEMBER: Operation = crate::closed!("member.remove", Word::Own, "Takes a member off the list; the last owner stays.", {
    email: Email = "The member's address.",
} -> ());

impl Rule {
    pub const NO_SUCH_MEMBER: Self = Self::new("{} is not a member");
    pub const LAST_OWNER: Self = Self::new("a company always has an owner: the last one stays");
}

impl<H: Host + 'static> Openbooks<H> {
    pub async fn remove_member(&self, org: OrgId, email: Email) -> Result<(), Error> {
        let (record, detail) = (members::record(&email), email.as_str().to_owned());
        self.write(org, REMOVE_MEMBER, record, detail, None, move |db| {
            Box::pin(async move {
                keep_an_owner(db, org, &email, true).await?;
                Ok(members::remove(db, org, &email).await?)
            })
        })
        .await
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
```

A core type says what it refuses and how it looks on the wire, in its own file:

```rust
impl Refusal {
    pub const BAD_ID: Self = Self::Rule("an id is above zero");
}

impl Shape for OrgId {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::ID)
    }
}
```

A host, and a test, match a broken rule by its name, as they matched a variant before:

```rust
let out = books.remove_member(org, ann).await;
assert!(matches!(out, Err(Error::Broke { rule: Rule::LAST_OWNER, .. })));
assert_eq!(OrgId::new(0), Err(Refusal::BAD_ID));
```

The area's test file checks the audit row of each of its own writes, and fails when a write has no case:

```rust
#[sqlx::test(migrations = false)]
async fn every_member_write_leaves_exactly_one_audit_row(pool: PgPool) -> Res<()> {
    let (books, org) = common::books(&pool, "none").await?;
    for op in common::writes("members") {
        let log = common::Log::mark(&books, org).await?;
        let (record, before, after) = match op.name() {
            "member.add" => {
                books.add_member(org, email("wes@example.com")?, Role::Staff, None).await?;
                ("member:wes@example.com", None, Some(wes("staff", false)))
            }
            "member.role" => { /* … */ }
            "member.remove" => { /* … */ }
            other => return Err(format!("{other} has no audit case").into()),
        };
        log.one_more(&books, org, op, record, before, after).await?;
    }
    Ok(())
}
```

## Slices

Each is one PR on its own issue, serial, in this order. None changes what a caller sees except the names in slice 2
and the `Mount` field in slice 1; the repo has no release tag yet, so the surface gate has nothing to compare.

| slice | what it builds | files off the list when it merges |
|---|---|---|
| 1. Lists and areas | `ci/gen.sh`; the three `lib.rs` and `areas.rs` generated; `members.rs` cut into `kernel.rs` and `areas/`; `Area`, and `Mount` holds areas; `schema.rs` and `org.rs` in the database crate | both `members.rs`, the three `lib.rs` |
| 2. Rules | `Refusal` and `Error` keep their shared cases and take a rule declared elsewhere; each type and area declares its own; the audit `Record` the same way if question 2 is yes | `refusal.rs`, `error.rs` |
| 3. Shapes | `Schema`, `Scalar`, `Field`, `Shape`, `Page`, `Never` move to the core; each type's `impl Shape` moves beside the type; scalars are data | `api.rs`, `openapi.rs` |
| 4. Tests and documents | `tests/common`; `tests/members.rs` cut by area; the audit test per area; the literal lists deleted; one API document per area; the migration list read, not typed | `tests/members.rs`, `tests/schema.rs`, `books.openapi.json` |

Slice 1 moves about 1,300 lines without changing them. No slice is a `--refactor` issue: each edits test files
for a new path or name, and slice 4 cuts one test into several. In slices 1 to 3 no assertion changes.

## Open questions, with what each costs

1. **Migration numbers.** `migrations/` is a folder already, but its numbers are a shared counter: #12, #16 and #17
   each add `0007_*.sql`. Git merges them without a conflict and the second one breaks staging, so each collision
   costs a renumber round. Recommended: a migration takes its issue's number (`0016_contacts.sql`), which no other
   PR can take. `migrate()` already applies whatever the database lacks and `check()` compares sets, so order of
   merging does not matter to them. The cost: versions no longer rise in merge order, so a host must apply what is
   missing, never "everything above my highest". If you keep the next free number instead, nothing changes here and
   the renumber rounds stay. Either way the three open PRs need distinct numbers before the second one merges.
2. **The audit record list.** `Record` in `crates/openbooks-db/src/audit.rs` is the same kind of list as `Error`: a
   variant, a key and a query per record, and #12, #16 and #17 each add to it. It has two merged PRs, so it is not
   on this list yet; it will be on the next. Recommended: open it in slice 2 (`shapes.md` has the shape). Saying no
   leaves it for next week's issue.
3. **The queue.** The slices move the files every queued issue adds to. Recommended: let #12, #16 and #17 land as
   they are (they are in their fix rounds), then run the four slices before #13 and #18 start. Running them
   alongside means each open PR is rebuilt over a moved tree.

## Next in line, not converted here

- `crates/openbooks-server/tests/arch.rs` (4 PRs) counts the fixtures with a literal; slice 1 adds two fixtures and
  reads the count from the folder instead.
- `crates/openbooks-core/src/ids.rs` (4 PRs) is code, not a list: four PRs each added an id type. If it reaches the
  list, the answer is one file per type, which the generated `lib.rs` makes free.
- The crates' `Cargo.toml` files (4 PRs each) change when a dependency is added; that stays an owner's call.
