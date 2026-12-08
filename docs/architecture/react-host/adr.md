## Summary

Decision: openworks' React-host decisions (openworks#313) are adopted as given, except where the 2026-12-08 amendment replaces them: no mount entry, no hash router, no Blocks HTML shell. The web package is one entry of plain data and functions: every screen, five functions over them, the typed client behind the caller's fetch, and the pack slots. One small React app in this repo (TanStack Router and Query, Blocks' React renderer) draws them standalone; a host mounts the same route under one path of its own, with its own sign-in, router and cache. Standalone, the session is a cookie the server sets and the page's script cannot read. Blocks comes only from npm and crates.io, at exactly 3.0.0.
Slices: eight follow-up PRs: (1) the shell read and (2) the book read on the server, (3) the fetch seam and the client generated from the API documents, (4) Blocks at exactly 3.0.0 from both registries, with the test that holds it, (5) the screen shape, the paths, the rail and the five functions with the book view, (6) pack parts and the five slots, (7) Customers with its first write, (8) the standalone app with its CI test. 1 to 3 can start now; 4 to 8 wait for Blocks 3.0.0 on the registries, which hold 2.2.0 today.
Answered (2026-12-08 amendment): (a) happy-dom and esbuild are taken as dev-only tools of `app/`, beside React, React DOM, TanStack Router and Query. (b) #61 waits for slices 1 to 6, which take the client, the five functions, the rail and the slots out of it.

# ADR: one React stack draws openbooks' screens as data (#203)

## Question

A host written in React with TanStack Router and Query wants openbooks' default screens and a country pack's inside
its own routes, drawn by `@jirathip-dev/blocks/react`, signed in once, with its own panels in them. openbooks' own
standalone app is to be the same stack. The owner has adopted openworks#313's answer
(`docs/architecture/react-host/` in the openworks repository) and, on 2026-12-08, replaced part of it. What does that
answer look like in openbooks, before #61 builds the web package?

## What the code says today

- `web/src/index.ts` and `packs/th/web/src/index.ts` are empty. Nothing is published, no release tag exists, and the
  surface gate holds no web name yet: every shape here is free to choose.
- The server's routes are `/<mount>/<company>/<operation>`: a read is a GET with its input in the query, a write a
  POST with a JSON body, a create takes an `Idempotency-Key`. The company is in every path. A refusal is a sentence.
- The API documents, one per area under `surface/books/`, type every input and answer and carry each operation's
  permission word. A test writes them from the Rust types. A client can be generated from them today.
- No read is shaped for a screen. The entries read lists headers only, so the approved book view would take one more
  read per entry; nothing answers who the caller is or which words they hold.
- A pack mounts its own operations under its own key (`Pack::mount`). The Thai pack's crate and web package are empty.
- #61's approved redraw (`61-round-3-blocks/` on the `design` branch) is eight screens of plain Blocks data, drawn
  with an eight-entry rail. #61's spec has since fixed the rail in book wording (eight groups) and the React stack.
- #202 (merged on 2026-12-08) bans React, other UI libraries, style and DOM code under `web/src` and each pack's web folder.
- Blocks today is a git pin: `crates/openbooks-server/Cargo.toml` names a commit of Blocks' repository and `deny.toml`
  allows that git source. No `package.json` names Blocks yet.
- Blocks' tag `v3.0` exists and is version 3.0.0; npm and crates.io still hold 2.2.0. At 3.0 the React adapter draws
  every block of the eight approved screens natively ([`README.md`](README.md), What was run).

## Options

The options for how a host draws openbooks (a div per route, React components, screens as data, Blocks' server mode)
were weighed in openworks#313 and are not weighed again: the owner adopted screens as data.

The amendment leaves one choice open: where the React code lives.

| | Option | For | Against |
|---|---|---|---|
| A | React inside `@openbooks/web` | one package | every screen file may reach for React; #202's bans go; a host is tied to our React and TanStack versions |
| B | a second published package holding the route | a host writes no route | the host's router and query library must match ours exactly, which is the clash decision 5 rules out; a second thing to release |
| C | **a private app in this repo, over the one entry** | the entry stays data any host draws; #202 stands as written; the app is the first host and the proof | a host writes one route of about forty lines, the one in the README |

Decision: C.

## The decisions adopted, and each one here

Not weighed again: the options and reasons are openworks#313's. The right column is this ADR's work. Where the
2026-12-08 amendment replaces the adopted text, the left column says so.

| | Adopted from openworks#313 | In openbooks |
|---|---|---|
| 1 | Screens are built in the browser. Where reads would be stitched together there, the server answers one screen-shaped read in plain JSON; rules stay in Rust. | Screen-shaped reads are needed for the shell and the book view now (slices 1, 2), and later for Today (#46), the documents tables and one document (#68, on #18's model) and the receipt's open invoices (#63). Each is an ordinary declared read in its area's file. Totals, what a void counts for and what settles first are answered by the server, never summed in a page. |
| 2 | Five plain functions over one entry per screen; a screen file exports `none`, `load`, a pure `page` and `act`. Every caller calls the five, so no screen exists twice. | `books({ packs, locale })` answers the five, because every page needs the packs and the language. An entry is one screen, not one rail entry, and names its own path. |
| 3 | **Replaced.** One entry point: the screens, the five functions, the typed client and the slots. No `mount()` entry, no hash router, no Blocks HTML shell. The standalone app is a React + TanStack Router/Query + `blocks/react` shell over that entry, as a host's is. | `@openbooks/web` is the entry and stays data. The app is `app/`, a private workspace (option C). Its route is one function of where it is mounted, so the app and a host's mount are the same code. |
| 4 | Slots are the same data for every caller, passed to `screen()`. Replacing a destination is a route of the host's own. A slot's action reaches the host. | #61's five slots are one `Slots` shape. A pack's web part is a `Part`: a screen's four members, answering slots. No part stands in for a default screen. |
| 5 | The product owns the paths, the host the router. `place` is null off the table; a screen moves only by `open`; an embedded screen has no rail. A host mounts openbooks and its packs under one `books/$` route. | Eight rail groups in book wording and each pack's key. The table is each screen's own `path`, so it is never a shared file. `destinations` holds the packs' rail entries too. The app turns the rail on; a host leaves it off. |
| 6 | One sign-in: the caller's fetch is the only way out; the package holds no token and draws no sign-in; a 401 is a `Refusal`. | The same, and the caller's fetch also adds the company. Standalone, the server's sign-in pages set a cookie the script cannot read (owner, 2026-12-08). |
| 7 | The caller's query layer (TanStack Query) owns loading, caching and refresh. `load` holds nothing, `key(at)` names the entry, the caller invalidates `key()` after `changed`. The standalone app does the same. | Unchanged. The view holds no label, so the language is not in the key. The app puts the company first in its keys. |
| 8 | **Replaced.** Blocks is consumed only from npm and crates.io, pinned to exactly `3.0.0`; never a git URL or a local path. Web work waits for the release that publishes it. | Slice 4 moves the crate off its git pin and holds both lockfiles to 3.0.0 with a test. Slices 4 to 8 wait for the registries. The CI example host of openworks#313 is the standalone app's own test here. |

## What the mapping decides, with reasons

1. **`books(setup)` answers the five functions.** openworks' are module-level; ours close over the packs and the
   language. Reason: a label is a message and a pack adds paths, loaders, panels and messages, so every one of the five
   needs them. One setup is also the one place a clash between two packs is refused.

2. **One entry per screen, with its own `path`.** Reason: #62 to #70 run side by side, and a new screen must be a new
   file. `place` matches the generated list; the table in [`shapes.md`](shapes.md) is a record of today's screens, not
   a file in the code. Screens that share a builder (the documents tables) share it from `web/src/kit/`.

3. **The rail is #61's eight groups, and a group's id is the head of its paths.** Receivables holds Invoices, Receipts
   and Customers under `/receivables/`, and so on. Reason: the path a person reads then says where the rail has them.
   Books' head is `ledger`: a host mounts under `books/`, and `books/books/journal` would read as a mistake.

4. **A part is a screen that answers slots.** `none`, `load`, a pure `fill` and `act`, plus its own screens and its
   messages. Reason: a pack's panel needs data of its own (the returns due, the tax invoice beside a bill), and a pack
   must work in a host with no line of host code. `load` loads each part's data with the screen's, so the caller's
   one cache entry holds both and one invalidation refreshes both.

5. **The five slots, by name.** `destinations` and `under` are links in the rail, known at setup; `document`, `today`
   and `ask` are blocks, loaded with the view. The Ask box is drawn by openbooks, as approved, only when `ask` is
   filled: openbooks has no assistant of its own to answer it. The pack's to-do row in the approved Today sits inside
   the default to-do list, which no slot reaches: it is a row in the Today read, added on the server by the pack
   (#46, #62). A slot adds blocks, never a row inside a default list.

6. **A `Call` carries no company.** `Send` adds the address, the company and the credential. Reason: the caller's
   session decides which company a person is in, and a company picked in the package would be a second answer to the
   same question. Standalone, the company is the first part of the app's path (`/<company>/today`), so a bookmark, a
   second tab and the redirect after sign-in all name it.

7. **The client is generated**, one file per area, by a node script with no dependency that `ci/gen.sh` runs. Each
   call carries its operation's permission word, which is what "not drawn without the word" is tested against.

8. **Sign-in handover: the server ends every sign-in in one cookie.** The standalone server (#72) draws its own
   sign-in pages with Blocks' page renderer, as the site example draws the hero page today. The email link (#80) and
   the OIDC callback both end the same way: the server sets a session cookie the script cannot read and redirects to
   the app, whose `Send` is a fetch to its own origin. Nothing writes a credential into the app, and the link's
   one-time code never reaches the bundle. Reason: the app then has nothing per provider, and a second provider is a
   server change only. The cost is a rule for #72: a write is refused unless it comes from the page's own origin.

9. **Data and redraw: the caller's cache, and one mounted view.** Adopted as decision 7. A redraw keeps focus and
   typed text because `page` gives the same ids for the same data and the route keeps one `BlocksView` mounted while
   the next screen arrives (run: the find box kept its element, focus and text across a write and its refresh).

10. **A refused write is an answer, not an error.** `act` answers the server's sentence as `Done.toast`; the caller
    hands the last toast back to `screen()`, which draws it as Blocks' `toast`. Reason: the rule and its sentence stay
    in Rust, and every caller shows them the same way with one line.

11. **The rail's links are real paths, and the app follows them.** Blocks' React `nav` draws a link as a plain link,
    which TanStack Router does not see. The app adds one listener (`app/src/links.ts`) that turns a click on a link
    to one of its own places into a router move (run: no page load). Where a move slips past it (Blocks' phone More
    sheet), the link still works: the server answers the app's page on every path. The app draws no menu of its own.

12. **The theme is two things.** The scheme pair goes to `BlocksView` as `look`. The style file reaches the page as
    the stylesheet Blocks writes from it, linked by the server's page beside Blocks' own. A host passes its own pair
    and style the same two ways and nothing else changes.

13. **The app draws the book view and Customers.** They are the two whose data the server can answer soonest: the
    book view is an approved page and has the Ask box for a host-filled slot; Customers has the list read and the only
    write a default screen can send today. The pack slot is an example part written in the app's test, with its own
    rail entry, screen, read and write against the canned server: the Thai pack has no operation yet.

## Consequences

- #61 changes before it starts: the amendment below. The foundations move to slices 1 to 6.
- A host writes one route by hand, the one in [`README.md`](README.md), and gets every default and pack screen. The
  route is not published: a package holding it would pin the host's React and TanStack to ours.
- #202 stands exactly as written: `web/src` and each pack's web folder hold no React, no CSS and no DOM code. Slice 8
  extends its CSS and DOM bans to `app/`, where only React, TanStack and Blocks may be imported.
- There is no live push. A screen is as fresh as the caller's cache policy makes it.
- Loaders arrive with their areas. Until an area has its read, its screen is drawn from `none`; the test's list of
  such screens is the plan's remaining work, in the code.
- The approved screens' data says `sidebar`, `prose` and `chips`. Blocks 3.0 reads them and names them `nav`, `text`
  and `choice`; the screens are built with the 3.0 builders, and the look is the same.
- Moving the crate from its git commit to 3.0.0 crosses Blocks' 3.0 renames, so slice 4 also touches the site
  example and the theme test. `web/theme/style.json` gains `buttons`, `figures` and `labels`, as the redraw asked.
- Moving the pin is a release of openbooks: the crate, `web`, `app` and a host must all hold the same Blocks.
- `sh ci/gen.sh` needs node wherever the arch check runs, since it now writes the client and the screens list.
- The app adds React, React DOM, TanStack Router and Query, their types and, with question (a), a DOM for node to the
  lockfile as tools of a private workspace: 25 packages in the run, over the `growth` of 10 in
  `.gatekeeper/deps.toml`, so slice 8 carries the owner's `Deps:` line. Its test runs node with the browser export
  condition, because TanStack Router loads its server build under node's.
- #72 serves the app: one page on every path under a company, with one root element and the two stylesheets; the
  bundle; the sign-in pages and the cookie; the same-origin rule for writes. This ADR fixes only what that page loads.
- Publishing `@openbooks/web` (its build at pack time, the tarball test) is the release work's (#153), not a slice
  here. In the repo the app and the pack import it by name through the workspace (run: node needs no build).
- A rail move through Blocks' phone More sheet is a page load until Blocks' React `nav` hands an in-app link to the
  view's `onOpen`. That is a change to Blocks and a new pin, so it is not asked for here.

## Follow-up issues

Each is one PR. 1, 2 and 3 stand alone and can start now. 4 waits for Blocks 3.0.0 on npm and crates.io.

| | Title | Holds | After |
|---|---|---|---|
| 1 | books: the shell read | a `shell` read in an area file of its own (word `read`): the company's name and line, the caller's name and words, what the company has used, the count of drafts waiting (0 until #60); its API document; its tests | |
| 2 | books: the book read | a `book` read beside the entries operations: one book's entries for a month, each with its lines, a void kept and not counted, the debit and credit totals, by series and account; its tests | |
| 3 | web: `Send`, `Refusal` and the generated client | `web/src/send.ts`; `ci/client.ts` run by `ci/gen.sh`; `web/src/client/` for every area; tests against a canned `Send`: each declared operation has a call, a create sends its key, a non-2xx throws with the server's sentence; the slice 3 lines of `arch.toml` | |
| 4 | deps: Blocks at exactly 3.0.0 from the registries | the crate's `blocks = "=3.0.0"` in place of the git commit, and `deny.toml`'s git allowance gone; the site example and the theme test on the 3.0 names; `web/theme/style.json`'s three new settings; `tests/pins.rs`: wherever either lockfile names Blocks it is 3.0.0 from its registry, and `Cargo.lock` names it; the slice 4 lines | the Blocks release |
| 5 | web: the screen shape, the paths, the rail and the five functions, with the book view | `screen.ts`, `shell.ts` with the eight groups, `draw.ts`, the screens folder and its generated list, `index.ts` and the package's `exports`; `@jirathip-dev/blocks` at exactly `3.0.0` in `web/package.json` (a peer and a dev dependency, its first use) with its reason in `.gatekeeper/deps.toml`; `look` and `style`; the book view against the approved page 06, without print, export and Ask, each listed in its test against #50, #52 and slice 6; tests: the four path rules, every built screen passes `check()`, equal data gives an equal screen, every action drawn is answered, a refused write answers its toast; the slice 5 lines | 1, 2, 3, 4 |
| 6 | web: parts and the five slots | `Part`, `Slots`, the filler; `books({ packs })` folds parts into all five; the Ask box on the book view; tests with a part written in the test: its path is a place, its rail entry and its `under` link are in `destinations`, its data loads with the view, its panel is drawn, its action reaches it, an action nobody owns answers `undefined`, two parts on one path are refused | 5 |
| 7 | web: Customers, the list and adding a customer | queued `--design`: the list, its find box and the add form, at 1440 and 390 with parts Blocks has; the `contacts` read gains `find` and `kind`; the screen file with `load` and `act`; the add drawn only with the `draft` word | 5 |
| 8 | app: the standalone React app, tested in CI | `app/` as laid out in the README; its gate file; the eight cases below; the reasons in `.gatekeeper/deps.toml` and the owner's `Deps:` line; `knip.json`, the `ts` projects and the root workspaces each gain the folder; the slice 8 lines | 6, 7 |

The app's eight cases, against a canned server: (1) the book view and Customers draw with no fallback and no check
fault; (2) a click on a rail link moves the router with no page load, and nothing reads the hash; (3) typed find text
and focus survive adding a customer and its refresh; (4) a part written in the test: its rail entry, its screen
through the same route, its panel in a slot; (5) a row tap and a book chip move the router; (6) a path off the table
is the router's 404; (7) a 401 calls `signedOut` with the place, and a refused write shows the server's sentence;
(8) the same route mounted under `books/$` beside a route and a query of the test's own, with another `Send`: every
call goes through that `Send`, its own route for one place ranks above ours, its Ask filler is drawn, and
invalidating `key()` leaves its own query alone.

## The amendment for #61

The text the orchestrator applies after approval:

> **Amendment (react-host ADR, #203).** #61 is built on `docs/architecture/react-host/`.
>
> - The web package `@openbooks/web` is one entry of data and functions: `books()` with its five functions (`place`,
>   `key`, `load`, `screen`, `act`), the typed client under `Send`, `Part` and the five slots (`destinations`, `under`,
>   `document`, `today`, `ask`), and the theme as `look` and `style`. It holds no React, no router and no DOM code.
>   There is no `mount()`, no Blocks HTML shell and no hash router. The standalone app is the private workspace
>   `app/`: React + TanStack Router + TanStack Query + `@jirathip-dev/blocks/react` over that entry, under
>   `/<company>/`, its session a cookie the server sets and the script cannot read.
> - Built by the ADR's slices, no longer here: the client generated from the OpenAPI documents (slice 3); Blocks at
>   exactly `3.0.0` from npm and crates.io, with the test that holds it (slice 4); the screen shape, the paths, the
>   rail's eight groups, the five functions, theme and locale, and the book view (slice 5); parts and the five slots
>   (slice 6); the standalone app (slice 8).
> - #61 keeps: the other screens of the approved redraw (Today, the receipt, the documents table and its Invoices
>   view, one invoice, the invoice form), each a screen file on its path in the ADR's table, with `none`, a pure
>   `page` and `act`, and no `load` until its area's read exists (the test lists each against its issue); the English
>   messages of every screen and the test that fails a pack's language missing one; the Blocks guard with 390 and
>   1440 screenshots; the token, chart and Show more tests as written.
> - Two tests are reworded. "A screen action that is not a declared operation" becomes: an action a default screen
>   draws that its `act` does not answer, or a call that is not in the generated client. "An action the caller's role
>   lacks the word for is not drawn" is held against the shell's words and the client's word per operation: with a
>   canned `Send`, no action a screen draws for a caller leads `act` to an operation whose word that caller lacks.
> - "A screen that reads a feature switch" stays; the in-use read is `shell.used`.
> - Blocked on: slices 1 to 6 of the ADR, in place of O7 and O81 (merged), #203 and the Blocks release (slice 4
>   carries it).

## Hot files

None is hot today: the web folders are empty. These would become hot, and are laid out so they never do.

| File | Class | Becomes |
|---|---|---|
| the list of screens | a central list | a collected folder, `web/src/screens/`, and `web/src/screens.ts` generated from it by `sh ci/gen.sh` |
| the path table | a central list | never one: each screen file names its `path` |
| the client's calls | generated | `web/src/client/`, one file per area, written by `sh ci/gen.sh` from the area's API document; never edited |
| the English messages | a central list | never one: each screen file carries its own `messages`; a pack's language is one file per screen in a folder of its own |
| `web/src/index.ts` | a list of re-exports | frozen once slice 5 writes it: a new export comes through a module it already names |
| the app's route | a switchboard | `app/src/` capped at 150 lines a file; it names no screen |
| CI and docs | split per area | a gate file of its own in `.gatekeeper/gates/`, already a collected folder |

The rail's eight groups are one list in `web/src/shell.ts` that changes when the product gains a rail entry, which a
screens issue does not: slice 5 writes every entry. A pack adds its own through its part. It stays a plain list.

## The `.drover/arch.toml` lines

#202's bans stay as they are; slice 8 extends some. Each new ban comes with its fixture in
`.drover/fixtures/`, as `crates/openbooks-server/tests/arch.rs` asks.

Slice 3 adds `"web/src/client/*.ts"` to `generated` (the `generate` line stays `sh ci/gen.sh`) and:

```toml
[[ban]]
pattern = "fetch("
paths = ["web/src/**", "packs/*/web/**"]
reason = "a screen reaches the server only through the Send it is handed: the caller's sign-in is the only one"
comments = true
```

Slice 4 adds (the test `crates/openbooks-server/tests/pins.rs` is what holds "exactly 3.0.0, from the registry" in
both lockfiles; the bans fail the usual ways around it early):

```toml
[[ban]]
pattern = "/jirathip-dev/blocks"
paths = ["Cargo.toml", "crates/*/Cargo.toml", "packs/*/Cargo.toml", "deny.toml", "package.json", "web/package.json", "packs/*/web/package.json", "app/package.json"]
reason = "Blocks comes from crates.io and npm at exactly 3.0.0: never its repository by URL"
comments = true

[[ban]]
pattern = ":jirathip-dev/blocks"
paths = ["Cargo.toml", "crates/*/Cargo.toml", "packs/*/Cargo.toml", "deny.toml", "package.json", "web/package.json", "packs/*/web/package.json", "app/package.json"]
reason = "Blocks comes from crates.io and npm at exactly 3.0.0: never its repository by URL"
comments = true
```

The npm name `@jirathip-dev/blocks` matches neither pattern; every git form of the repository matches one. A local
path names no repository, so only the test catches it: a path dependency has no registry in the lockfile.

Slice 5 adds `"web/src/screens.ts"` to `generated`, `"web/src/index.ts"` to `frozen`, and:

```toml
[[collect]]
dir = "web/src/screens"
glob = "*.ts"

[[ban]]
pattern = "@tanstack"
paths = ["web/src/**", "web/package.json", "packs/*/web/**"]
reason = "the web package has no router and no query library: the caller brings its own"
comments = true

[[ban]]
pattern = "blocks/react"
paths = ["web/src/**", "web/package.json", "packs/*/web/**"]
reason = "the React adapter is the caller's: openbooks hands it a screen as data"
comments = true

[[ban]]
pattern = "blocks/shell"
paths = ["web/src/**", "packs/*/web/**", "app/**"]
reason = "no Blocks HTML shell: one renderer, blocks/react, draws every screen"
comments = true

[[ban]]
pattern = "location."
paths = ["web/src/**", "packs/*/web/**"]
reason = "openbooks reads no URL: the caller's router owns it and hands over a path"
comments = true

[[ban]]
pattern = "web/src/"
paths = ["packs/*/web/**", "app/**"]
reason = "a pack and the app import the web package by name, as a host must"
comments = true
```

Slice 8 adds `"app/**"` to the `paths` of the three country-word bans and of #202's bans on a stylesheet, `style=`,
`.style.`, `innerHTML`, `document.createElement`, `className` and each UI library but React, and:

```toml
[[ban]]
pattern = "fetch("
paths = ["app/**"]
except = ["app/src/send.ts"]
reason = "the app reaches the server only through its one Send"
comments = true

[[ban]]
pattern = "HashHistory"
paths = ["app/**"]
reason = "no hash router: the app's places are real paths"
comments = true

[[ban]]
pattern = "hashchange"
paths = ["app/**"]
reason = "no hash router: the app's places are real paths"
comments = true

[[size]]
paths = ["app/src/**/*.ts"]
max_file_lines = 150
```
