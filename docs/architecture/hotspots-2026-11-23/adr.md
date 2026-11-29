## Summary

Decision: Every feature so far edited the same twelve files, because each crate keeps its lists in one place: the modules, the operations, the errors, the wire shapes, the test of every write and the one API document. Each list is split so that a feature's entries live in the feature's own files. A small script writes the module lists from the folders, each area carries its own operations, rules, tests and API document, and what is left of the shared files is frozen or capped.

Slices: four PRs, one after the other, none changing behaviour: (1) the module lists and one file per area; (2) errors declared beside the code that raises them; (3) wire shapes declared beside their types; (4) tests and the API document per area.

Open questions: (1) The three open PRs (#12, #16, #17) each add a migration numbered 0007. Number a migration by its issue (recommended), or keep the next free number and renumber on every collision? (2) Also open the audit record list, which is not on this week's list but which all three open PRs add to (recommended)? (3) Hold #13 and #18 until the four slices land (recommended), or let them run alongside?

# ADR: hotspots week of 2026-11-23: a feature's entries live in the feature's files (#102)

Status: proposed (architect lane, 2026-11-29). Read `README.md` first: it has the table of all twelve files and
how a new area reads afterwards.

## Question

Twelve files are on the list. Which of them are lists, which are code that a list sits inside, and what takes each
one off the list without the same collisions coming back in another file?

## Where it stands

- The three `lib.rs` files changed only by `mod` and `pub use` lines, plus the migrate code that sits in the
  database crate's one.
- `crates/openbooks/src/members.rs` (583 lines) is three things: the `BOOKS` list of all 20 operations with the
  `if` chain that serves them; the path every read and write takes (`Openbooks`, `read`, `write`, `Call`); and the
  member, audit and tool operations. Every area edits the first, uses the second and never needs the third.
- `Refusal` and `Error` are an `enum` plus a `match` of sentences. Entries are appended at the end, so two PRs
  always meet in the same two hunks.
- A new kind of scalar edits three files. #17 adds `Schema::Quantity`: the variant and its `impl Shape` in `api.rs`,
  an arm in `openapi.rs`, an arm in `tools.rs`.
- The tests repeat the lists as literals: a word per operation (`tests/members.rs:74`), a name, word and tool flag
  per operation (`tests/api.rs:162`), a driver per write and the counts `12` and `15` (`tests/members.rs:256`,
  `408`, `439`), the migrations `[1, 2, 3, 4, 5, 6]` (`tests/schema.rs:17`).
- `surface/books.openapi.json` is one file for the whole mount. A test rewrites it when it is stale.
- The open PRs show what comes next: each adds `migrations/0007_*.sql`, and each adds variants to `Record` in
  `crates/openbooks-db/src/audit.rs` (`README.md`, questions 1 and 2).
- How drover counts (read in its source): a file leaves the list when it is gone from the tip, or listed `frozen`,
  `generated` or `shared`. A file that only gets quieter stays listed for 14 days. A `frozen` file is judged
  against the base's `arch.toml`, so the PR that freezes a file may still add to it. The check runs `generate`
  itself, in the lane and in CI, so the command must not need a build.

## Options

**A. Leave the lists and mark the files `shared` under a size cap.** One line of config takes all twelve off the
list. The collisions stay as they are: a list appended at its end conflicts every time two PRs add to it.

**B. Collect at build time**: a `build.rs` that globs the folder and an `include!`, or a registry crate. No list is
checked in. But `cargo fmt` and the editor do not follow modules declared in generated code, so those files would go
unformatted; a registry crate is a new dependency that runs before `main`; and neither helps an `enum`.

**C. Checked-in lists written by a script, and the closed lists opened** so that an entry is declared beside its
code (chosen). Two finer choices inside it:

- *An `enum` per area nested in the shared one, or an open value.* Nesting still adds a variant, a sentence and a
  `From` to the shared file for each new area. An open value adds nothing (chosen).
- *One generated API document, or one per area.* One file means every PR that adds an operation conflicts with every
  other one in flight, and each pays an update round to regenerate. A file per area never meets another area's PR
  (chosen).

## Decision

**D1. A script writes the module lists.** `sh ci/gen.sh` writes the three `lib.rs` files from the `.rs` files
beside them, and `crates/openbooks/src/areas.rs` from `crates/openbooks/src/areas/`. A module's `pub` items are the
crate's public items (`pub use x::*`), so a re-export line is never edited again; a foreign type a module speaks
(`Member`, `Account`) is re-exported by that module. The database crate keeps its modules namespaced (`pub mod`).
The script is plain `sh`, needs no build and writes a file only when its bytes change (`shapes.md`).

**D2. The app crate is a kernel and areas.** `members.rs` is cut into `kernel.rs` (the path every read and write
takes) and `areas/members.rs`, `areas/audit.rs`, `areas/assistant.rs`; `chart.rs` moves to `areas/chart.rs`. An
area hands the kernel one value, `AREA`: its operations, the function that serves its tools, and what it sets up
when a company opens. `Mount` holds areas, so `BOOKS` is the generated list and the `if` chain in `serve_books` is
gone: a tool is answered by the area that declares it. In the database crate `schema.rs` takes the migrate code
and `org.rs` the company's own queries.

**D3. A rule is declared beside the code that keeps it.** `Refusal` is frozen at two shapes: the one refusal that
carries values (two currencies that do not mix) and a sentence. `Error` keeps the ten cases the kernel raises
and gains one, a broken `Rule` with what it was about. A core type declares its refusals and an area its rules as
associated constants in its own file (`Refusal::BAD_ID`, `Rule::LAST_OWNER`), so they read and match as the
variants did. Every sentence stays as it is. With question 2, `Record` opens the same way: a key and the query
that reads its state, made by a function beside the table.

**D4. A type says its own wire shape, in its own file.** `Schema`, `Field`, `Shape`, `Page` and `Never` move to the
core (`shape.rs`); the app re-exports them, so `openbooks::Shape` stays. Each core type and each database row
implements `Shape` where it is defined. The seven scalar variants become one, `Schema::Scalar`, carrying the JSON
type, format, minimum and scale as data, so a new kind of scalar edits neither `openapi.rs` nor `tools.rs`.

**D5. An area's tests are the area's file.** `tests/members.rs` is cut into `tests/kernel.rs`, `tests/audit.rs` and
the member tests that stay. The test of every write becomes one test per area over that area's writes; a write
with no case fails it, and `tests/api.rs` fails an area that declares a write and has no `tests/<area>.rs`. Shared
helpers live in `tests/common/` (#12 starts it). The literal lists of words and tool flags are deleted: the API
document pins both for every operation, and a change to one shows in the PR's diff. `tests/schema.rs` reads the
versions from `migrations()`.

**D6. One API document per area.** `surface/books/<area>.openapi.json` is the mount's document cut to one area's
operations. The test that writes `books.openapi.json` today writes these, and fails on a file no area owns. They
are not listed `generated`: the command that writes them needs a build, which the arch check cannot wait for. The
test job is their check, as it is today.

**D7. What is left is capped.** The files that are code and keep their paths (`api.rs`, `openapi.rs`, the database
crate's `members.rs`, the tests) are listed `shared`, each under a size cap close to its size, so adding to one of
them again fails the check instead of passing unseen.

**D8. The kernel names no area and an area names no other area** (`boundaries.md`). Two bans in `arch.toml` hold
it, each with its fixture.

## Consequences

- A new area adds files and edits none of the twelve. Two areas in flight share only the generated lists, which
  are rewritten, never merged.
- Nobody can `match` every `Refusal` or every rule any more, and a rule is a sentence anyone can make. Nothing
  matches them all today except the two `Display` impls. In return a release that adds a rule breaks no host.
- `Mount` changes shape (`areas` for `operations` and `serve`), and `Refusal::BadId` becomes `Refusal::BAD_ID` at
  64 places, `Error::LastOwner` becomes `Rule::LAST_OWNER` at 37. No release tag exists, so the surface gate
  passes; after the first release each would be a breaking change.
- The core gains the wire vocabulary. It is data only: no JSON, no float, no dependency. A pack, which may use
  the core alone, can now say the shape of its own types.
- The operations in `BOOKS` come in area order, by file name. The API document's paths and the tool list change
  order once.
- An operation that moves to another area after a release reads to the surface gate as removed. Move it before the
  release or raise the version.
- A frozen `error.rs` and `refusal.rs` mean a new kernel case or a refusal that carries values needs an ADR. That
  is the intent: both change what every host handles.
- `lib.rs` can no longer be edited by hand. A module with nothing `pub` gets no `pub use` line; `testing` stays a
  `pub mod` because the script names it.
- `crates/openbooks-server/tests/arch.rs` runs the arch gate in an empty tree with only the config copied in. It
  must copy `ci/gen.sh` too, and the script must write nothing for a crate that is not there.
- A conflict in a generated list: take either side, run `sh ci/gen.sh`, commit. A conflict in an area's API
  document (two PRs on the same area): take either side, run `cargo test -p openbooks --test api`, commit.

## As built (#117)

PR #117 landed the decision with two small departures:

- **`tool.call` is not in the every-write test (D5).** Its kind is a call, so `Operation::is_write` is false and
  `common::writes("assistant")` is empty. The call writes nothing itself: each tool it reaches is an operation
  declared and tested in its own area. `the_route_to_a_tool_is_no_write_of_its_own_and_still_takes_a_body` in
  `tests/api.rs` holds that.
- **`maybe` and `rows` did not move to `areas/chart.rs` with the rest of `chart.rs` (D2).** `maybe` went to
  `openapi.rs` and `rows` to `tools.rs`. The chart and items areas use both (entries too, since #122), and D8 bans
  an area from naming another, so they stay on the kernel side next to the JSON and the reply they build.

## The `.drover/arch.toml` lines

Top-level keys go before any table. Each block is what the slice's PR adds or changes; `[[size]]` rules are checked
together, so a file under two of them keeps the smaller cap.

Slice 1, lists and areas:

```toml
generated = [
    "crates/openbooks-core/src/lib.rs",
    "crates/openbooks-db/src/lib.rs",
    "crates/openbooks/src/lib.rs",
    "crates/openbooks/src/areas.rs",
]
generate = "sh ci/gen.sh"
shared = ["Cargo.toml", ".drover/arch.toml", ".drover/rules.md", "README.md", "crates/openbooks-db/src/members.rs"]

[[collect]]
dir = "crates/openbooks/src/areas"
glob = "*.rs"

[[ban]]
pattern = "areas::"
paths = ["crates/openbooks/src/**"]
except = ["crates/openbooks/src/lib.rs"]
reason = "the kernel names no area and an area names no other: areas meet in the database crate"
comments = true

[[ban]]
pattern = "super::"
paths = ["crates/openbooks/src/areas/*.rs"]
reason = "the kernel names no area and an area names no other: areas meet in the database crate"
comments = true

[[size]]
paths = ["crates/openbooks-db/src/members.rs"]
max_file_lines = 200
```

Slice 2, rules. No `[[collect]]` names the core's `src`: a collected glob that matched `refusal.rs` would lift its
freeze.

```toml
frozen = [".github/workflows/ci.yml", "crates/openbooks-core/src/refusal.rs", "crates/openbooks/src/error.rs"]
```

Slice 3, shapes:

```toml
shared = [
    "Cargo.toml", ".drover/arch.toml", ".drover/rules.md", "README.md", "crates/openbooks-db/src/members.rs",
    "crates/openbooks/src/api.rs", "crates/openbooks/src/openapi.rs",
]

[[size]]
paths = ["crates/openbooks/src/api.rs"]
max_file_lines = 220

[[size]]
paths = ["crates/openbooks/src/openapi.rs"]
max_file_lines = 300
```

Slice 4, tests and documents. The tests fall under the 600-line rule that is there already:

```toml
shared = [
    "Cargo.toml", ".drover/arch.toml", ".drover/rules.md", "README.md", "crates/openbooks-db/src/members.rs",
    "crates/openbooks/src/api.rs", "crates/openbooks/src/openapi.rs", "crates/*/tests/**",
]

[[collect]]
dir = "surface/books"
glob = "*.json"
```
