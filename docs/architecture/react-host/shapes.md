# Shapes, paths, slots and boundaries

Types are sketches for the impl lanes: the names and fields are decided, the bodies are not. Usage is in
[`README.md`](README.md), the reasons in [`adr.md`](adr.md).

## The way out: `Send`

web/src/send.ts. The server's routes are `/<mount>/<company>/<operation>`: a read is a GET with its input in the query,
a write a POST with a JSON body. A `Call` is that route without the company, the address and the credential.

```ts
/// A call to a declared operation as it leaves the package.
export type Call = { mount: string; operation: string; method: "GET" | "POST"; query?: string; body?: string; key?: string };

/// The server's answer, unread.
export type Reply = { status: number; body: string };

/// The one way out of the package. Whoever writes it adds the address, the company and the credential.
export type Send = (call: Call) => Promise<Reply>;

/// A reply that is not a 2xx, with the server's sentence. 401 means signed out.
export class Refusal extends Error {
  readonly status: number;
  readonly sentence: string;
}
```

- `mount` is `books`, or a pack's own key for the operations it mounts. `key` is a create's `Idempotency-Key`.
- `load` makes the key of each create its page offers and keeps it in the data, so the same form sent twice is one
  write, and the next load brings a new key.
- The package holds no token, no cookie and no address. Nothing in it calls `fetch`.

## The client, generated

web/src/client/`<area>`.ts, one file per document under `surface/books/`, written by `ci/client.ts` (plain node, no
dependency), which `ci/gen.sh` runs. A pack's documents give `packs/<pack>/web/src/client/` the same way.

```ts
export type Contact = { code: string; name: string; kind: "customer" | "supplier" | "customer_and_supplier" | "employee"; email?: string };

/// Lists the customers, suppliers and employees by code, a page at a time.
export const contacts = (send: Send, input: { after?: string }): Promise<Page<Contact>> => read(send, "books", "contacts", input);

/// Adds a contact, or changes the one with its code.
export const contactSave = (send: Send, input: ContactSave): Promise<void> => write(send, "books", "contact.save", input);

export const words = { contacts: "read", "contact.save": "draft" } as const;
```

A create takes its key last: `memberAdd(send, input, key)`.

`read` and `write` (in `web/src/send.ts`) build the `Call`, throw a `Refusal` on a reply that is not a 2xx and parse
the body. A reply is trusted as typed: the document is written from the Rust types that answer, and a test holds them
together. Only this folder builds a `Call`.

## What a screen file is written against

web/src/screen.ts.

```ts
import type { Action, Block, Toast } from "@jirathip-dev/blocks";
import type { Fill, Group, Page, Say, Shell } from "./shell.ts";

/// Where a path points: its screen, the rail group it sits under (null: a pack's own rail entry), its named parts and the query it reads.
export type At = { screen: string; at: Group | null; path: string; picked: Record<string, string>; query: Record<string, string> };

/// What a page is drawn with: the place, the shell, the slots' filler and the messages of the language.
export type Drawn = At & { shell: Shell; fill: Fill; say: Say };

/// What an action did, told to whoever owns the router and the cache.
export type Done = { open?: string; toast?: Toast; changed?: true };

/// One screen. `Data` is plain JSON: it can be cached, compared and sent.
export type Entry<Data> = {
  at: Group | null;
  path: string;
  query?: readonly string[];
  messages: Record<string, string>;
  none: Data;
  load?: (send: Send, at: At) => Promise<Data>;
  page: (data: Data, at: Drawn) => Page;
  act?: (a: Action, data: Data, at: At, send: Send) => Promise<Done | undefined>;
};
```

- `path` is the screen's own line of the path table: `/ledger/journal/:book`. Its head is its group's; a part after
  a colon is named in `picked`. Only the names in `query` are read, in that order; any other is dropped.
- `page` is pure and synchronous: the same data and place give the same page with the same ids. That is what lets a
  redraw keep its focus.
- `load` holds nothing between calls and reaches the server only through the client. A screen whose area has no read
  yet has no `load` and is drawn from `none`; a test lists each such screen against the issue that brings its read.
- `act` answers the actions its screen owns and `undefined` for any other, which then goes to a part or the host. A
  move answers `open`, a write answers `changed`. A default screen's action names hold no dot; a part's are
  `<its key>.<name>`.
- `messages` are the screen's own, in English; `at.say(key)` reads one in the language asked for.

A screen file, whole (slice 7's; the builder below `page` is ordinary Blocks builders):

```ts
export type Customers = { contacts: Contact[]; next: string | null };

export const screen: Entry<Customers> = {
  at: "receivables",
  path: "/receivables/customers",
  query: ["find"],
  messages: { title: "Customers", add: "Add a customer" },
  none: { contacts: [], next: null },
  load: async (send, at) => listed(await contacts(send, { kind: "customer", ...at.query })),
  page: (data, at) => list(data, at),
  act: async (a, data, at, send) => (a.action === "add" ? added(await contactSave(send, entered(a))) : found(a, at)),
};
```

## The five functions

web/src/draw.ts, exported from `@openbooks/web`. `books()` is set up once with the packs and the language and holds
nothing else; the five functions find a screen in the generated list and in the parts, and name none.

```ts
import type { Action, Built, Toast } from "@jirathip-dev/blocks";

export type Setup = { packs?: readonly Part[]; locale?: string };

/// Everything one screen at one place is drawn from: the cacheable unit. It holds no label of any language.
export type View = { at: At; shell: Shell; data: unknown; parts: Record<string, unknown> };

export type Books = {
  /// The rail's entries in order, the packs' among them, labelled in the language.
  destinations: readonly Destination[];
  /// The place a path points at; null when neither openbooks nor a pack owns the path.
  place: (path: string) => At | null;
  /// The cache key of a place's view; with no place, the prefix of every openbooks key.
  key: (at?: At) => readonly string[];
  /// Loads the shell, the place's data and each part's. No cache, no retry: those are the caller's.
  load: (send: Send, at: At) => Promise<View>;
  /// Builds the screen, checked as Blocks' `built()` checks it. `rail` draws the rail with `rail(path)` as each link; `said` draws a toast.
  screen: (view: View, o?: { slots?: Slots; rail?: (path: string) => string; said?: Toast }) => Built;
  /// Answers an action on a drawn view; undefined when it is neither openbooks' own nor a part's.
  act: (send: Send, view: View, a: Action) => Promise<Done | undefined>;
};

export const books: (setup?: Setup) => Books;
```

- `view.at.screen` narrows `data` to that screen's type, as the generated list types it.
- `act` answers a write the server refused as `{ toast }` with the server's sentence. It throws only a 401 and a
  reply that is no refusal, so a caller has one path for what to say and one for signed out.
- Also from `@openbooks/web`: `look` (the scheme pair of `web/theme/`, passed through Blocks' gate, for `BlocksView`),
  `style` (the style file, for the stylesheet Blocks' `css(look, style)` writes), `Refusal`, the types here, and each
  screen's types under its name (`customers.Customers`).

web/src/shell.ts holds what every page shares:

```ts
export type Group = "today" | "receivables" | "payables" | "bank" | "inventory" | "ledger" | "reports" | "setup";
export type Word = "read" | "reports" | "draft" | "approve" | "own";

export type Link = { label: string; icon?: string; open: string };

/// A rail entry: one link, or a group that opens its first entry and lists them all.
export type Destination = Link & { id: string; entries: readonly Link[] };

/// What every screen shares, from the `shell` read.
export type Shell = { company: string; line: string; me: { name: string; words: Word[] }; used: string[]; waiting: number };

/// What a screen's builder answers; `screen()` adds the rail, the toast and the checks.
export type Page = { id?: string; title?: string; actions?: Act[]; blocks: Block[] };

/// A message in the language asked for, English when that language lacks it.
export type Say = (key: string, values?: Record<string, string | number>) => string;

/// The in-screen slots as a page places them: empty when nobody fills one.
export type Fill = { document: () => Block[]; today: () => Block[]; ask: (placeholder: string) => Block[] };
```

A page draws an action only when `shell.me.words` holds the word its operation needs. `shell.used` is what the company
has used: a part of a form not in it sits behind Show more. No screen reads any other switch.

## The rail and the paths openbooks owns

The rail is #61's, in book wording: eight groups, written once in `web/src/shell.ts`. A group's `id` is the head of
its paths. Books' head is `ledger`, so a host that mounts under `books/` never reads `books/books`.

| `id` | In the rail | Entries and their paths |
|---|---|---|
| `today` | Today; its badge is `shell.waiting` | `/today` |
| `receivables` | Receivables | Invoices `/receivables/invoices` · Receipts `/receivables/receipts` · Customers `/receivables/customers` |
| `payables` | Payables | Bills `/payables/bills` · Payments `/payables/payments` · Suppliers `/payables/suppliers` |
| `bank` | Cash & Bank | `/bank` |
| `inventory` | Inventory | `/inventory` |
| `ledger` | Books | Journal `/ledger/journal` · General ledger `/ledger/general` · Chart of accounts `/ledger/accounts` · Fixed asset register `/ledger/assets` |
| `reports` | Reports | Trial balance `/reports/trial-balance` · P&L `/reports/profit-and-loss` · Balance sheet `/reports/balance-sheet` · VAT/WHT `/reports/tax` |
| `setup` | Setup, the footer | `/setup` |

`destinations` is this list, then each pack's own entries; a pack's `under` links are added to their group's entries.

The screens that exist as approved pages, on those paths. Every other rail entry gets its screen file from the issue
that builds its area (#63 to #70); until then its path is no place.

| Screen file | Path | Query | Approved page | Built by |
|---|---|---|---|---|
| `today` | `/today` | `draft` | 01 | #61 |
| `invoices` | `/receivables/invoices` | `month`, `find` | 03, Invoices | #61 |
| `invoice-new` | `/receivables/invoices/new` | | 05 | #61 |
| `invoice` | `/receivables/invoices/:document` | | 04 | #61 |
| `receipt-new` | `/receivables/receipts/new` | `customer`, `open` | 02 | #61 |
| `customers` | `/receivables/customers` | `find` | slice 7's design | slice 7 |
| `journal` | `/ledger/journal` | `type`, `month`, `find` | 03, all types | #61 |
| `book` | `/ledger/journal/:book` | `month`, `series`, `account` | 06 | slice 5 |

There is no path table in the code: each screen file names its `path`, and `place` matches against the generated
list. A new screen is a new file, and moving one is one line. The approved pages were drawn with the older
eight-entry rail; #61's redraw in book wording may move a page, and then changes that one line. A host mounts the
paths under any prefix; inside a screen a path is always written from the head, never with the host's prefix.

Four rules, each with its test in slice 5:

- **A literal part ranks above a named one** (`/receivables/invoices/new` above `/receivables/invoices/:document`),
  and two screens never match one path equally.
- **A screen navigates only by a tap's `open` or an action's `Done.open`.** No block but the rail carries an `href` to
  an openbooks path, so every move goes through `onOpen` or `onAction` and the caller's router.
- **Every `open` a default screen writes is a place.** One that is not yet is in the test's list against the issue
  that gives it a home; the list shrinks to none.
- **`key(at)` is the whole place**: `["openbooks", ...the path's parts, ...the query it reads]`; `key()` is
  `["openbooks"]`. The company is not in it: a caller that serves several puts its own company first, as the app does.

## Slots and parts

One shape for every caller and for packs: the five slots of #61.

```ts
export type Filler = { pack: string; blocks: Block[] };

export type Slots = {
  destinations?: Link[];
  under?: Partial<Record<Group, Link[]>>;
  document?: Filler[];
  today?: Filler[];
  ask?: Filler & { action: string };
};

/// A pack's web part: written like a screen, answering slots where a screen answers a page.
export type Part<Data = unknown> = {
  key: string;
  screens?: readonly Entry<any>[];
  listed?: (say: Say) => Pick<Slots, "destinations" | "under">;
  none?: Data;
  load?: (send: Send, at: At) => Promise<Data>;
  fill?: (data: Data, at: Drawn) => Pick<Slots, "document" | "today" | "ask">;
  act?: (a: Action, data: Data, at: At, send: Send) => Promise<Done | undefined>;
  messages?: Record<string, Record<string, string>>;
};
```

| Slot | Where it lands | A pack | A host, the app included |
|---|---|---|---|
| `destinations` | the rail, after the default groups | `listed`, with the screen in `screens` | a part of its own in `packs`; or its own menu and route, with nothing passed |
| `under` | a default group of the rail, after its own entries | `listed`, with the screen in `screens` | a part of its own |
| `document` | beside the document shown | `fill` | `slots.document`, computed while rendering |
| `today` | on Today, under the to-do list | `fill` | `slots.today` |
| `ask` | the Ask box on Today and in a book; drawn only when filled | `fill` | `slots.ask` |

- A part's own screens sit under `/<key>/`. Two parts, or a part and a default screen, that claim one path are refused
  at setup. Replacing a default screen is a route of the host's own, never a part.
- The whole-screen slots are known at setup, so `destinations` and `place` need no data; the in-screen slots are
  loaded with the view. `screen()` draws each part's fillers first, then the caller's `slots`.
- A filler's block ids start with its part's key and a dash, so Blocks' `check()` never finds an id twice.
- An action in a filler is `<key>.<name>` for a part: `act` hands it to that part. Any other action that no default
  screen owns answers `undefined` and is the caller's.
- `ask` names its own action. openbooks draws the box as approved and sends that action; what the filler has said so
  far is its `blocks`, drawn under the box.
- `messages` is a set of messages per language: a pack that brings a language carries every default screen's
  messages in it, and a test fails one that misses a key.

## The standalone app

`app/`, private. It imports `@openbooks/web` and the packs by name, as a host does.

```ts
/// Where and how the route is mounted: by the app under a company, by a host or a test under a prefix of its own.
export type Mounted = {
  parent: AnyRoute;
  path: string;
  base: (params: Record<string, string>) => string;
  send: (params: Record<string, string>) => Send;
  signedOut: (from: string) => void;
  packs?: readonly Part[];
  locale?: string;
  rail?: boolean;
  slots?: () => Slots;
  mine?: (a: Action) => Promise<Done>;
};

/// app/src/books.ts: the one route that draws every place under its prefix.
export const booksRoute: (o: Mounted) => AnyRoute;

/// app/src/send.ts: a fetch to the page's own origin for one company; the cookie is the browser's to send.
export const sameOrigin: (company: string) => Send;

/// app/src/links.ts: a plain click on a link to a place under the router's own paths becomes a router move.
export const follow: (router: AnyRouter) => void;
```

- The app's paths are `/<company><openbooks' path>`: `/acme/ledger/journal/rv`. The company is the first part of the
  path, so a bookmark, a second tab and the server's redirect after sign-in all name it. Its cache keys are
  `[company, ...key(at)]`.
- `slots` is called while rendering, so it may read the caller's own hooks. `mine` gets an action `act` did not answer.
- `signedOut` is called on a 401 from a load or an action, with the place to come back to.
- The app holds no HTML, no stylesheet and no element of its own. The server's page (#72) gives it one root element
  and links Blocks' stylesheet and the theme's, which the server writes from `web/theme/` with the Blocks crate.
- The route keeps the last toast in its own state and hands it back as `said`.

## Which module may call which

```
the app, or a host ──▶ @openbooks/web ──▶ @jirathip-dev/blocks (core)
      │           └──▶ a pack's web ────▶ @openbooks/web (types, and the helpers the client calls)
      └──▶ @jirathip-dev/blocks/react, React, TanStack Router and Query
```

| Module | May import | Never | Held by |
|---|---|---|---|
| `web/src/screens/`, one screen | `screen.ts`, `shell.ts`, `kit/`, the client folder, Blocks' core | another screen, the DOM, `fetch`, the URL | bans; the node tests run with no DOM |
| `web/src/client/` | `send.ts` | `fetch`, storage, a screen | generated; ban |
| `web/src/draw.ts` | the generated list, `screen.ts`, `shell.ts`, Blocks' core | the URL, a screen by name | bans |
| anything under `web/src`, a pack's web folder | | React, Blocks' React adapter and HTML shell, a router, a query library, CSS and DOM code | #202's bans and this ADR's; the `package.json` has none |
| a pack's web folder | `@openbooks/web` by name, its own client folder | a file under `web/src` by path, another pack | ban |
| `app/src/` | `@openbooks/web` and the packs by name, Blocks' core and React adapter, React, TanStack Router and Query | a file under `web/src` by path, Blocks' HTML shell, a hash history, `fetch` outside `send.ts`, CSS, an element or style of its own, a country | bans; a size cap of 150 lines a file |
| everything | Blocks from crates.io and npm at exactly 3.0.0 | Blocks by git URL or local path | the pin test, bans |

## One screen in a host

openworks#313's chart, unchanged but for the parts. The standalone app is a host. The router holds the place and the
query layer the data; openbooks holds neither.

```mermaid
stateDiagram-v2
    [*] --> loading: the route matches and place(path) is a place
    [*] --> not_found: place(path) is null (the router's 404)
    loading --> drawn: load resolved (the cache holds the view, the parts' data in it)
    loading --> signed_out: load threw Refusal 401
    loading --> failed: load threw anything else (the router's error view)
    drawn --> loading: open, to a place not in the cache
    drawn --> drawn: open, to a place in the cache
    drawn --> acting: an action reaches act()
    acting --> drawn: Done without changed (a refused write says its toast), or undefined and the host answered
    acting --> refreshing: Done with changed (the caller invalidates key())
    acting --> signed_out: act threw Refusal 401
    refreshing --> drawn: load resolved
    note right of loading: coming from drawn, the old screen stays up until the new view is in
    note right of refreshing: the same BlocksView takes the next screen, so focus and typed text stay
```

The caller's one duty for the redraw: keep the `BlocksView` mounted from `drawn` through `refreshing` and through
`loading` on the same route. A router loader that fills the cache before the component reads it does that.

## The standalone session

The app has no state here: `send` is signed in or it answers 401. The states are the server's (#72, #80), and the
credential is a cookie the server sets and the script cannot read.

```mermaid
stateDiagram-v2
    [*] --> signed_out: no session cookie
    signed_out --> link_sent: the person gives an email on the server's sign-in page (#80)
    signed_out --> at_issuer: the person picks the company's OIDC issuer (#72)
    link_sent --> signed_in: the link is opened once, in time. The server spends it, sets the cookie and redirects to the app
    link_sent --> signed_out: the link is spent or too old
    at_issuer --> signed_in: the callback sets the same cookie and redirects to the app
    signed_in --> signed_in: the app draws, each fetch carries the cookie
    signed_in --> signed_out: a reply is 401 and signedOut() loads the sign-in page with the place to come back to
    note right of link_sent: an email that is no member's gets the same page and no link
```
