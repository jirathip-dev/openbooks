# Boundaries: who may call whom

The four layers stay as `arch.toml` has them: core, then db, then app, then server; a pack over the core only.
This ADR adds one line inside the app crate, between the kernel and the areas, and says where a declaration goes
in the other two.

## Inside the app crate

```text
areas/<name>.rs  ──►  kernel.rs, api.rs, error.rs, tools.rs, openapi.rs, host.rs, hooks.rs, pack.rs
                 ──►  openbooks_db::<its tables>, openbooks_core
kernel and the rest  ──►  each other, openbooks_db::{schema, org, members, audit, events}, openbooks_core
areas.rs (generated)  ──►  every area's AREA, and nothing else
```

- **The kernel names no area.** It reaches them only through `BOOKS`: `Tools::new` for a tool, `create_company`
  for each area's `open`. It may read members, the audit log and events in the database crate, because admitting
  a caller and recording a write are its own work.
- **An area names no other area.** Two areas that need the same fact (journal lines need an account) both read it
  from the database crate's module for that table. What an area makes `pub` is the crate's surface for hosts, not
  a door for its neighbours.
- **An area's only way to write is `Openbooks::write`**, and its only way to read is `Openbooks::read`. Both stay
  `pub(crate)` in `kernel.rs`. That is what keeps one audit row per write.
- **A rule belongs to the module that raises it**: an area's in its file, the kernel's ten cases in `error.rs`.

Held by the two bans of slice 1 (`areas::` anywhere in the crate but the generated `lib.rs`; `super::` in an area
file), each with a fixture under `.drover/fixtures/`, as `.drover/rules.md` asks of every ban.

## In the core and the database crate

- A core module holds a type with all it says about itself: its checks, its refusals, its wire shape. It may use
  `refusal`, `shape` and other type modules. `shape.rs` knows no domain type: it implements `Shape` for the
  standard types only.
- A database module holds one area's tables: the queries, the row types with their wire shapes, the audit records.
  It may use the core, `schema` for `refused`, and `audit` for `Record`. `org.rs` is the one module that calls
  others when a company is created (`chart::add_project`).
- `audit.rs` names no table but its own once `Record` is open: it runs the query a record brings.

## The one statechart: a write, unchanged

Nothing in this ADR adds state. The stateful thing it moves is the path of a write, from `members.rs` to
`kernel.rs`; the move must keep this order, which the kernel tests cover.

```mermaid
stateDiagram-v2
    [*] --> Admitted: the caller is a member and the role and the host's narrowing allow the word
    [*] --> Refused: SignedOut, NotMember or Forbidden
    Admitted --> Answered: the key was sent with this request before
    Admitted --> Refused: the key was sent with another request
    Admitted --> Locked: no key, or a new one
    Locked --> Worked: company row locked, state before read, the area's closure ran
    Locked --> Refused: the closure broke a rule
    Worked --> Recorded: one audit row, one event, before_commit of the host and then the pack
    Recorded --> Committed: the answer is kept under the key
    Refused --> [*]: the host rolls back and no row is left
    Answered --> [*]: the first answer, nothing written
    Committed --> [*]: after_commit in order, a failed event waits for the next call
```

A first sign-in is the one write inside `Admitted`: the member is tied to the user id and a `member.join` row is
recorded before the operation itself.
