// What cannot be read must never look like nothing: an open server without a readable record still costs
// money, and a config.toml that cannot be read may hold caps.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { type Limit, type Page, type Server, type Snapshot, snapshotQuery } from "@/lib/api";
import { CloudAccounts } from "./cloud-accounts";
import { Cost } from "./cost";
import { Limits } from "./limits";
import { Overview } from "./overview";
import { ServerPage } from "./server";
import { RunningServers } from "./servers";
import { CapSettings } from "./settings";
import { Snapshots } from "./storage";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: ReactNode }) => <a>{children}</a>,
  useSearch: () => ({}),
  useNavigate: () => () => undefined,
}));

const page = { id: "any", title: "Title", question: "Question?" } as Page;
const hour = (from: number) => new Date(Date.now() + from * 3_600_000).toISOString();
const limit = (span: Limit["span"], more: Partial<Limit>): Limit => ({
  account: null,
  project: null,
  span,
  cap: null,
  used: 0,
  reserved: 0,
  left: null,
  at_least: false,
  ...more,
});

/** Nothing has run and nothing is set, but for what a test says. */
const home = (more: Partial<Snapshot>) =>
  ({
    servers: [],
    open_servers: 0,
    runs: [],
    copies: [],
    kept: [], waiting: [],
    spending: {
      zone: "UTC",
      today: 0,
      month: 0,
      per_hour: 0,
      still_reserved: 0, kept_month: 0, kept_per_month: 0, kept_at_least: false,
      days: [],
      by_account: [],
      by_project: [],
      at_least: false,
      open_at_least: false,
    },
    limits: [limit("day", {}), limit("month", {})],
    providers: [],
    accounts: [],
    settings: { file: "/config.toml", fields: [], in_force: [] },
    project: null,
    computer: { newer: null },
    problems: [],
    service: { runs: true, says: "It runs", log: "/home/me/.anyrig/service/log", work: [] },
    notices: [],
    units: [],
    ...more,
  }) as unknown as Snapshot;

function draw(what: ReactNode, snapshot: Snapshot): string {
  const client = new QueryClient();
  client.setQueryData(snapshotQuery.queryKey, snapshot);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{what}</QueryClientProvider>)
    .replace(/<[^>]+>/g, " ")
    .replaceAll("\u00a0", " ")
    .replace(/\s+/g, " ");
}

const empty = home({});
const damaged = home({
  open_servers: 1,
  spending: { ...empty.spending, at_least: true, open_at_least: true },
  limits: [limit("day", { cap: 5_000_000, at_least: true }), limit("month", { at_least: true })],
});

test("only a computer where nothing ran sees the first steps", () => {
  expect(draw(<Overview page={page} />, empty)).toContain("Nothing has run on this computer yet");
  // A past server whose record cannot be read is in no list, and its cost is missing.
  const past = home({ spending: { ...empty.spending, at_least: true } });
  for (const one of [damaged, past]) expect(draw(<Overview page={page} />, one)).not.toContain("Nothing has run");
});

test("an open server that cannot be read counts, and every sum beside it is the least it can be", () => {
  const overview = draw(<Overview page={page} />, damaged);
  expect(overview).toContain("Open servers 1 at least $0.00 an hour together");
  expect(overview).toContain("Set aside at least $0.00");
  expect(overview).toContain("1 open server is not in this list");
  expect(overview).not.toContain("No server runs now");
  const running = draw(<RunningServers page={page} />, damaged);
  expect(running).toContain("1 open server is not in this list");
  expect(running).not.toContain("No open server");
  expect(draw(<RunningServers page={page} />, empty)).toContain("No open server");
  expect(draw(<Cost page={page} />, damaged)).toContain("Per hour now at least $0.00");
  // Spent, set aside and left of the day.
  expect(draw(<Limits page={page} />, damaged)).toMatch(/\$5\.00 at least \$0\.00 at least \$0\.00 cannot be told/);
});

test("something kept that cannot be read is named, and no page says that nothing is kept", () => {
  const hidden = home({ spending: { ...empty.spending, at_least: true, kept_at_least: true } });
  expect(draw(<Overview page={page} />, hidden)).toContain("something that cannot be read here, at a cost that is not known");
  expect(draw(<Snapshots page={page} />, hidden)).toContain("Something that is kept is in no list here");
  expect(draw(<Snapshots page={page} />, hidden)).not.toContain("anyrig keeps no snapshot");
  expect(draw(<Snapshots page={page} />, empty)).toContain("anyrig keeps no snapshot");
  expect(draw(<Overview page={page} />, home({ spending: { ...empty.spending, at_least: true } }))).not.toContain("Still billing without");
});

test("a config.toml that cannot be read leaves caps and accounts not known", () => {
  const problem = { cause: "config", message: "Other users can read it", fix: "Run chmod 600", server: null };
  const wrong = home({ problems: [problem] });
  const limits = draw(<Limits page={page} />, wrong);
  expect(limits).toContain("not known");
  expect(limits).not.toMatch(/\bnone\b|no limit/);
  expect(draw(<CloudAccounts page={page} />, wrong)).not.toContain("No account yet");
  for (const text of [draw(<CapSettings page={page} />, wrong), draw(<CloudAccounts page={page} />, wrong)]) {
    expect(text).toContain("are not known here");
  }
});

const drawn = (server: Server) => draw(<ServerPage id="a" />, home({ servers: [server], open_servers: 1 }));

test("a server shows what is still set aside, and a gone one shows nothing set aside", () => {
  const open = {
    id: "a",
    name: "build",
    labels: {},
    state: "proved",
    open: true,
    started_at: hour(-1),
    proved_end: hour(3),
    reserved_end: hour(3),
    gone_at: null,
    cost_so_far: 2_000_000,
    price_per_hour: 2_000_000,
    most_it_can_cost: 8_000_000,
    still_reserved: 6_000_000,
  } as unknown as Server;
  expect(drawn(open)).toContain("Money set aside $6.00, for the time until");
  expect(drawn(open)).not.toContain("$8.00");
  expect(drawn({ ...open, still_reserved: null })).toContain("Money set aside not known");
  const gone: Server = { ...open, state: "gone", open: false, gone_at: hour(0), still_reserved: null };
  expect(drawn(gone)).not.toContain("set aside");
});
