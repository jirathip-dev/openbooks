## Summary

Decision: openworks' React-host decisions (openworks#313) are adopted as given, except where the 2026-12-08 amendment replaces them: no mount entry, no hash router, no Blocks HTML shell. The web package is one entry of plain data and functions: every screen, five functions over them, the typed client behind the caller's fetch, and the pack slots. One small React app in this repo (TanStack Router and Query, Blocks' React renderer) draws them standalone; a host mounts the same route under one path of its own, with its own sign-in, router and cache. Standalone, the session is a cookie the server sets and the page's script cannot read. Blocks comes only from npm and crates.io, at exactly 3.0.0.
Slices: eight follow-up PRs: (1) the shell read and (2) the book read on the server, (3) the fetch seam and the client generated from the API documents, (4) Blocks at exactly 3.0.0 from both registries, with the test that holds it, (5) the screen shape, the paths, the rail and the five functions with the book view, (6) pack parts and the five slots, (7) Customers with its first write, (8) the standalone app with its CI test. 1 to 3 can start now; 4 to 8 wait for Blocks 3.0.0 on the registries, which hold 2.2.0 today.
Answered (2026-12-08 amendment): (a) happy-dom and esbuild are taken as dev-only tools of `app/`, beside React, React DOM, TanStack Router and Query. (b) #61 waits for slices 1 to 6, which take the client, the five functions, the rail and the slots out of it.

# React host: one React stack draws openbooks' screens, standalone or in a host (#203)

Read this file, then [`adr.md`](adr.md) (the adopted decisions, each mapped to openbooks; what the amendment replaces;
consequences; the follow-up issues; the amendment for #61; the `.drover/arch.toml` lines) and
[`shapes.md`](shapes.md) (the types, the paths, the slots, which module may call which, two statecharts).

The decisions themselves are openworks#313's (`docs/architecture/react-host/` in the openworks repository). They are
not weighed again here.

## How a host reads

One route under the host's own prefix draws every destination, the packs' screens included. The host's query layer
holds the data and its router holds the place.

```tsx
import { useState } from "react";
import { queryOptions, useQueryClient, useSuspenseQuery } from "@tanstack/react-query";
import { createRoute, notFound, redirect, useLocation } from "@tanstack/react-router";
import type { Toast } from "@jirathip-dev/blocks";
import { BlocksView } from "@jirathip-dev/blocks/react";
import { books, look, Refusal, type At, type Send } from "@openbooks/web";
import { th } from "@openbooks/th-web";

const send: Send = async (call) => {
  const query = call.query ? `?${call.query}` : "";
  const r = await fetch(`/api/${call.mount}/${session.company}/${call.operation}${query}`, {
    method: call.method,
    body: call.body,
    credentials: "include",
    headers: { ...(call.body && { "content-type": "application/json" }), ...(call.key && { "idempotency-key": call.key }) },
  });
  return { status: r.status, body: await r.text() };
};

const { place, key, load, screen, act } = books({ packs: [th], locale: "en" });
const view = (at: At) => queryOptions({ queryKey: key(at), queryFn: () => load(send, at) });
const inside = (l: { pathname: string; searchStr: string }) => place(l.pathname.slice("/books".length) + l.searchStr);

export const ledger = createRoute({
  getParentRoute: () => root,
  path: "books/$",
  loaderDeps: ({ search }) => search,
  loader: async ({ context, location }) => {
    const at = inside(location);
    if (!at) throw notFound();
    return context.queries.ensureQueryData(view(at)).catch((e) => {
      if (e instanceof Refusal && e.status === 401) throw redirect({ to: "/sign-in" });
      throw e;
    });
  },
  component: Ledger,
});

function Ledger() {
  const at = inside(useLocation())!;
  const shown = useSuspenseQuery(view(at)).data;
  const [said, say] = useState<Toast>();
  const answer = useAssistant();
  const navigate = ledger.useNavigate();
  const queries = useQueryClient();
  const go = (path: string) => navigate({ to: `/books${path}` });
  return (
    <BlocksView
      screen={screen(shown, { said, slots: { ask: { pack: "Assistant", action: "ask-ours", blocks: answer.blocks } } })}
      look={look}
      onOpen={(to) => "open" in to && go(to.open)}
      onAction={async (a) => {
        const done = (await act(send, shown, a)) ?? (await mine(a));
        say(done.toast);
        if (done.changed) await queries.invalidateQueries({ queryKey: key() });
        if (done.open) go(done.open);
      }}
    />
  );
}
```

`session`, `useAssistant` and `mine` are the host's own; everything else is the package's.

- **Its sign-in and its company** are the only ones: `send` is the host's fetch. A 401 is the host's redirect.
- **The packs' screens and panels** need no host code: `books({ packs })` finds a pack's path, loads its data with the
  screen's and draws its panels. A pack's rail entry is in `destinations`.
- **Its own panel in a default screen** is a slot filled while rendering, from its own state: the `slots` line above.
  The action it names (`ask-ours`) is not openbooks' own, so `act` answers `undefined` and `mine` gets it.
- **Its own screen for one destination** is its own route: `path: "books/receivables/customers"` ranks above the
  splat. A tap that opens `/receivables/customers` anywhere still arrives through `onOpen` and lands there.
- **Its menu** is its own links, drawn from `destinations`; `shown.shell.waiting` is Today's count. An embedded screen
  carries no rail.
- **A refused write** is not thrown: `act` answers the server's sentence as `done.toast`, and `said` draws it.
- **Its language** is `locale`. Data in the cache holds no label, so a change of language draws again without a load.

## How the standalone app reads

The app in this repo is the first host. Its route is the one above, written once in `app/src/books.ts` as a function
of where it is mounted; the app mounts it under the company, with the rail on and the server's own sign-in.

```ts
import { th } from "@openbooks/th-web";
import { booksRoute } from "./books.ts";
import { follow } from "./links.ts";
import { sameOrigin } from "./send.ts";

const root = createRootRouteWithContext<{ queries: QueryClient }>()();
const app = booksRoute({
  parent: root,
  path: "$company/$",
  base: (at) => `/${at.company}`,
  send: (at) => sameOrigin(at.company),
  packs: [th],
  rail: true,
  signedOut: (from) => location.assign(`/sign-in?next=${encodeURIComponent(from)}`),
});
const queries = new QueryClient();
const router = createRouter({ routeTree: root.addChildren([app]), context: { queries } });
follow(router);
createRoot(document.getElementById("app")!).render(
  createElement(QueryClientProvider, { client: queries }, createElement(RouterProvider, { router })),
);
```

- `sameOrigin(company)` is a plain fetch to the server the page came from. It adds the company and nothing else: the
  session is a cookie the browser sends and the script cannot read. There is no token in the app.
- The app draws nothing of its own. The rail is Blocks' `nav` inside each screen (`rail: true`), the page it loads in
  is the server's, and both stylesheets (Blocks' and the theme's) are linked by that page.
- `follow(router)` turns a click on a rail link into a router move. The links are real paths, so a move that slips
  past it (the phone's More sheet) still works as a page load.
- A test mounts the same `booksRoute` under `books/$` beside a route and a query of its own, with another `send`:
  that is the host case, proven on the code the app runs.

## How a pack's web part reads

A part is written like a screen: what it holds with no data, a loader, a pure builder and its actions. Its builder
answers slots where a screen's answers a page. The Thai pack, first:

```ts
import type { Part } from "@openbooks/web";
import * as certificates from "./screens/certificates.ts";
import * as vatReturn from "./screens/vat-return.ts";
import { due, type Due } from "./client/returns.ts";

export const th: Part<{ due: Due[] }> = {
  key: "th",
  screens: [certificates.screen, vatReturn.screen],
  listed: (say) => ({
    destinations: [{ label: say("th.certificates"), icon: "▣", open: "/th/certificates" }],
    under: { reports: [{ label: say("th.vat-return"), open: "/th/vat-return" }] },
  }),
  none: { due: [] },
  load: async (send, at) => ({ due: at.screen === "today" ? await due(send, {}) : [] }),
  fill: (data, at) => ({ today: data.due.length ? [{ pack: at.say("th.name"), blocks: [returnsDue(data.due, at)] }] : [] }),
  act: async (a, data, at, send) => filed(a, send),
  messages: { th: thai, en: english },
};
```

## Layout

```
ci/client.ts                       writes the client from the API documents; run by ci/gen.sh
web/                               @openbooks/web, the one entry: data and functions; no React, no router, no DOM
  src/send.ts                      Call, Reply, Send, Refusal; the two helpers the client calls
  src/client/<area>.ts             generated: one typed call per operation, and each operation's word
  src/screen.ts                    what a screen file and a part are written against: At, Drawn, Done, Entry, Part, Slots
  src/screens/<screen>.ts          one screen: its path, data types, messages, none, load, page, act
  src/screens.ts                   generated: the list of the folder
  src/kit/<name>.ts                a builder two screens share (the documents table); a screen never imports a screen
  src/shell.ts                     Shell, the rail's groups, the slots' filler
  src/draw.ts                      books(): place, key, load, screen, act; it names no screen
  src/index.ts                     the entry
  theme/                           the scheme pair and the style, as today
packs/th/web/src/index.ts          the Thai pack's part
app/                               @openbooks/app, private: the standalone app
  src/send.ts                      the same-origin fetch: the company from the path, the session in the cookie
  src/books.ts                     the route above, as a function of its prefix and its Send; plain .ts over createElement
  src/links.ts                     a click on a link to one of the app's own paths becomes a router move
  src/main.ts                      the router, the query client, the root
  test/app.test.ts                 a canned server and the eight cases of adr.md
.gatekeeper/gates/app.toml         the app's test, run by node with the browser export condition
crates/openbooks-server/tests/pins.rs   both lockfiles hold Blocks 3.0.0 from its registry
```

## Slices

Each is one PR; the issues are worded in [`adr.md`](adr.md).

1. **The shell read** (server): the company, the caller's words, what the company has used, Today's count.
2. **The book read** (server): one book's entries with their lines and totals, as the approved book view shows them.
3. **The fetch seam and the generated client.** `Send`, `Refusal`, one typed call per declared operation.
4. **Blocks at exactly 3.0.0** from crates.io and npm; the git pin and its allowance go; the pin test.
5. **The screen shape, the paths, the rail and the five functions**, with the book view as the first screen.
6. **Parts and the five slots.**
7. **Customers**: the list and adding a customer, the first write. It starts with a design stage.
8. **The standalone app** and its gate: the book view, Customers and one pack slot, tested in CI.

## What was run

In a scratch folder outside the repo, on 2026-12-08, with Blocks' tag `v3.0` (`124cdda7`, package version 3.0.0, its
committed `web/dist`), React 19.3.1, TanStack Router 1.171.0 and Query 5.108.6, happy-dom 21.0.4, node 24.22, and the
eight screens of the approved redraw (`61-round-3-blocks/` on the `design` branch) as data:

| Run | Result |
|---|---|
| `npm view @jirathip-dev/blocks versions`, `cargo search blocks` | npm holds 0.0.0 and 2.2.0, crates.io 2.2.0: 3.0.0 is tagged and not yet on either registry |
| Blocks 3.0's `check()` on the eight approved screens | no fault on any. Their data still says `sidebar`, `prose` and `chips`, which 3.0 reads under the old names and writes as `nav`, `text` and `choice` |
| each block's kind against the React adapter's native kinds at 3.0 | every block of all eight screens is drawn natively. `lines` (the invoice's lines, the receipt's adjustments) fell back at 2.3.0 and is native since blocks#769. Only `island` and `glance` are not native; no screen uses them |
| `built()` on each, 200 times | 0.004 to 0.07 ms a screen |
| the route above in miniature (`node --conditions=browser run.mjs`, exit 0): a browser-history router, a query per place, a canned server, the approved book view with a rail of real paths, a Customers screen with a find box and an add form | seven cases pass: the book view draws with 0 fallbacks and 0 faults; a click on a rail link moves the router with no page load; type "Ch" in find, add a customer, invalidate: 3 rows become 4, the same input element, still focused, still "Ch"; the host's slot is drawn; a book chip moves the router by `Done.open`; a path off the table is the router's 404; a 401 lands on sign-in |
| the same under plain `node` | exit 1: TanStack Router loads its server build under node's export condition. The gate runs node with `--conditions=browser` |
| a two-package npm workspace whose `exports` names `./src/index.ts`, imported by name from the other package | node runs it with no build step (exit 0): the app and a pack can import `@openbooks/web` by name in the repo |
| lockfile packages the miniature adds beside Blocks | 25 |

Not run: the five functions, the generated client and the app as laid out above (none exists); the phone's More sheet
in a real browser; the server's sign-in pages and cookie (#72, #80).
