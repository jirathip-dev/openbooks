## Summary

Decision: The one hot file was the core's catch-all for five unrelated things, so every feature edited it. It is cut into one file per concept: dates, book kinds, the caller's keys, the project id. What stays is the rule for an id and the two ids every call carries, and that remainder is frozen, so the next type must go to a file of its own. No name moves for any caller.

Slices: one PR that changes no behaviour and edits no test: four new files, the module list rewritten by the existing script, one config line and one rule line.

Open questions: none.

# ADR: hotspots week of 2026-12-07: the core's ids file is cut by concept and frozen (#209)

Status: proposed (architect lane, 2026-12-08). Read `README.md` first: it has the seven PRs, how a new type reads
afterwards and the run that proved the cut.

## Question

`crates/openbooks-core/src/ids.rs` had seven merged PRs in 14 days. It is code, not a list. What takes it off the
hotspots list so that the same collisions do not come back in it or in the file next to it?

## Where it stands

- The file is 210 lines and five things: the id rule with three ids, `BookKind`, `Month` and `Date`, the two
  caller's keys, and the wire shapes of four of those types.
- It behaves like a list in three places. A new type adds a constant to the one `impl Refusal` block at the top,
  its code in the middle and its `impl Shape` at the bottom. Two PRs that each add a type meet in the first and the
  last of those every time.
- Of the seven PRs, four added types and three changed one. Only `Date` drew more than two: one added it, two
  changed it (`README.md`, the table).
- The last ADR (#102) already made each core file own its refusals and wire shape, and made `lib.rs` generated.
  `contact.rs` (#100) is a core concept added since, in its own file; it was never in `ids.rs`.
- How drover counts: a file leaves the list when it is gone from the tip or listed `frozen`, `generated` or
  `shared`. A `frozen` file is judged against the base's `arch.toml`, so the PR that freezes it may still edit it.

## Options

**A. List it `shared` under a size cap.** One config line. The three shared hunks stay, so the conflicts stay; the
cap only stops the file growing past a number.

**B. One file per type, `ids.rs` deleted.** The file is gone from the tip, so it leaves the list. But it makes nine
small files, the id rule still needs a home that every id file names, and `Month` and `Date` are one concept
(`Date` holds a `Month` and reads its fields).

**C. Declare the ids in a list and generate the code.** A generator for four lines per id, and the list it reads is
the same hot file under another name.

**D. Cut by concept, keep the id rule where it is, freeze what is left** (chosen). One finer choice inside it:
`ci/gen.sh` re-exports a file only when a line in it starts with `pub `, and today the macros declare the structs,
so a file holding only a macro call would drop out of the crate.

- *Teach the script to re-export every file.* A file with nothing public then gets an unused `pub use`, which fails
  the build under `-D warnings`, and the script changes for every crate it writes.
- *Write each struct out and let the macro write only the `impl`* (chosen). The script is untouched and every
  public type is found by `grep "pub struct"`.

## Decision

**D1. One file per concept.** `ids.rs` is cut as `shapes.md` lays out: `project.rs` (`ProjectId`), `book.rs`
(`BookKind`), `token.rs` (`IdempotencyKey`, `Origin`), `date.rs` (`Month`, `Date`). Each takes its refusals and its
wire shape with it. `ids.rs` keeps `Refusal::BAD_ID`, the `id!` macro, `OrgId`, `UserId` and their wire shape.

**D2. A type is declared where it lives; a macro writes only its `impl`.** `id!(Name)` and `token!(Name, REFUSAL)`
take a struct that is already written out with its doc line and derives. `id!` is exported to the crate
(`pub(crate) use id;`) and names `$crate::Refusal`, so a file that calls it imports nothing. `token!` stays private
to `token.rs`.

**D3. Every public path stays.** `sh ci/gen.sh` rewrites `lib.rs`, which re-exports each file, so
`openbooks_core::Date` and the rest read as before. No other crate, no pack and no test file changes.

**D4. `ids.rs` is frozen.** It is added to `frozen` in `.drover/arch.toml`. A PR that adds a line to it fails the
arch check. A new id is four lines in the file of its concept (`ContactId` in `contact.rs`); a new concept is a
new file.

**D5. A rule line tells a lane before the check does.** One line in `.drover/rules.md`, which every impl brief
carries, enforced by the freeze.

## Consequences

- The file leaves the hotspots list when the PR merges. Laid out this way, the seven PRs would have put at most
  four in one file (`date.rs`): the one that created the core, then three on `Date` itself. The bar is five.
- Two PRs that each add a core type share only the generated `lib.rs`. A conflict there: take either side, run
  `sh ci/gen.sh`, commit.
- A change to what an id is (another width, another rule), or a third id that every call carries, needs an ADR,
  because `ids.rs` is frozen. That is the intent: both change every host and every table.
- `refusal.rs` and `ids.rs` are frozen and sit in a folder that takes new files freely. No `[[collect]]` names the
  core's `src`: a collected glob that matched them would lift both freezes (as #102 found).
- `date.rs` is where the next crowding would be. It is one type growing, not a list. If it reaches the bar,
  `Month` moves to `month.rs` and `Date`'s `Display` reads it through `year()` and `month()`.
- Blame on the moved lines starts at this PR; `git log --follow` and `git blame -C` reach the history behind it.
- The macro's old form, `id!(Name, "doc")`, is gone in the same PR. One way to declare an id is left.
- No state is added and no statechart is needed: every type here is a value checked once when it is built.
- No open branch touches the core's `src` (checked against all eight open issue branches at staging 8528aca), so
  nothing in flight needs an update round for this.
- `crates/openbooks-core/tests/core.rs` still tests every core type in one file. It is `shared` under the 600-line
  cap and is not converted here (`README.md`, last section).

## The `.drover/arch.toml` lines

The one PR changes the top-level `frozen` key to:

```toml
frozen = [
    ".github/workflows/ci.yml",
    "crates/openbooks-core/src/refusal.rs",
    "crates/openbooks/src/error.rs",
    "crates/openbooks-core/src/ids.rs",
]
```

No `[[collect]]`, `generated` or `[[size]]` line is added: `crates/openbooks-core/src/lib.rs` is already listed
`generated` with `generate = "sh ci/gen.sh"`, and the new files fall under the 600-line rule that is there.

The line the same PR adds to `.drover/rules.md` (17 of its 30 lines after):

```text
- don't add a type to crates/openbooks-core/src/ids.rs: a core type goes in the file of its concept, or a new one (enforced by: arch-check `frozen`)
```
