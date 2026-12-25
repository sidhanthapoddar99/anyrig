// The pages about money: what nobody knows is never $0.00, and no provider is paid by opening a page.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { type Bills, type Comparison, type Credits, type Page, type Report, type Snapshot, snapshotQuery, type StillBilling as Still } from "@/lib/api";
import { AccountTroubles } from "@/components/account-troubles";
import { net, signed } from "@/lib/net";
import { Bill } from "./bill";
import { CreditsPage } from "./credits";
import { Reports } from "./reports";
import { StillBilling } from "./still-billing";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => <a href={to}>{children}</a>,
  useSearch: () => ({}),
  useNavigate: () => () => undefined,
}));

const page = { id: "any", title: "Title", question: "Question?" } as Page;
const home = {
  servers: [],
  providers: [{ name: "aws", title: "AWS", built: true, tried: true }],
  accounts: [{ name: "main", provider: "aws", profile: "p", region: "us-west-2", default: true, open_servers: 0 }],
  settings: { file: "/config.toml", fields: [], in_force: [] },
  problems: [],
  notices: [],
  units: [],
} as unknown as Snapshot;

function draw(what: ReactNode, look: string[], said: unknown): string {
  const client = new QueryClient();
  client.setQueryData(snapshotQuery.queryKey, home);
  client.setQueryData(["look", ...look], said);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{what}</QueryClientProvider>)
    .replace(/<[^>]+>/g, " ")
    .replaceAll("\u00a0", " ")
    .replaceAll("&#x27;", "'")
    .replace(/\s+/g, " ");
}

const row = (more: Partial<Comparison>): Comparison => ({
  account: "main",
  provider: "aws",
  account_id: "1234",
  zone: "UTC",
  state: "not-asked",
  word: "not asked",
  says: "Nobody has asked",
  fix: null,
  counted: 12_310_000,
  at_least: false,
  billed: null,
  difference: null,
  gaps: [],
  not_ours: null,
  whole: null,
  not_told: null,
  things: [],
  counted_until: null,
  read_at: null,
  question_cost: 10_000,
  is_fresh: false,
  problem: null,
  ...more,
});
const bills = (one: Comparison): Bills => ({
  month: "2026-12",
  title: "December 2026",
  accounts: [one],
  asked_for: 0,
  next_question: 20_000,
  due_question: 20_000,
});

test("an amount that goes the other way has its sign, and never two", () => {
  expect(net({ amount: 1, is_less: true })).toBe("-$0.01");
  expect(net({ amount: 0, is_less: true })).toBe("$0.00");
  expect(signed({ amount: 1_250_000, is_less: false })).toBe("+$1.25");
  expect(signed({ amount: 1_250_000, is_less: true })).toBe("-$1.25");
});

test("a bill that nobody has is a dash, and the button says what the question costs", () => {
  const text = draw(<Bill page={page} />, ["bills", ""], bills(row({})));
  expect(text).toContain("$12.31 – – not asked");
  expect(text).toContain("Ask again, up to $0.02");
  expect(text).not.toContain("$0.00");
});

test("every difference has its name and its sentence", () => {
  const gaps = [{ name: "tax", title: "Tax", amount: { amount: 900_000, is_less: false }, says: "Tax on the account." }];
  const one = row({ state: "compared", word: "compared", billed: { amount: 13_210_000, is_less: false }, difference: { amount: 900_000, is_less: false }, gaps });
  expect(draw(<Bill page={page} />, ["bills", ""], bills(one))).toContain("+$0.90 Tax Tax on the account.");
});

test("what the bill does not tell apart is named, and only where there is some", () => {
  const compared = { state: "compared", word: "compared", billed: { amount: 12_310_000, is_less: false }, not_ours: 0 } as const;
  const text = (not_told: number) => draw(<Bill page={page} />, ["bills", ""], bills(row({ ...compared, not_told })));
  expect(text(700_000)).toContain("Not explained, no tag: $0.70.");
  expect(text(0)).not.toContain("Not explained");
});

test("a credit stands with its rate, and one without a worth has no dollars", () => {
  const credit = {
    name: "Units",
    source: "provider" as const,
    state: "live",
    at_most: false,
    first: null,
    per_hour: null,
    lasts_seconds: null,
    expires: null,
    expires_on: null,
    is_about: false,
    expires_text: "not known",
    expiring: null,
    days_left: null,
    only_for: [],
  };
  const units = { amount: "1520", unit: "compute units", dollars: 152_000_000, worth: null, text: "1,520 compute units, about $152.00 at $0.10 each" };
  const akt = { amount: "40", unit: "AKT", dollars: null, worth: null, text: "40 AKT" };
  const said: Credits = {
    accounts: [
      {
        account: "main",
        provider: "aws",
        credits: [
          { ...credit, id: "a", left: units },
          { ...credit, id: "b", name: "Wallet", source: "entered", left: akt },
        ],
        says: "",
        read_at: null,
        problem: null,
      },
    ],
    warnings: ["Units expire in 3 days."],
  };
  const text = draw(<CreditsPage page={page} />, ["credits"], said);
  for (const words of [units.text, "Units expire in 3 days.", "40 AKT", "Remove"]) expect(text).toContain(words);
  // Only what a person typed in can be removed by one.
  expect(text.match(/Remove/g)).toHaveLength(1);
});

test("a thing without a price says so and is in no sum", () => {
  const said: Still = {
    things: [
      {
        kind: "snapshot",
        id: "snap-1",
        record: null,
        name: null,
        account: "main",
        region: "us-west-2",
        whose: "not anyrig",
        project: null,
        state: "kept",
        since: null,
        bytes: 5_000_000_000,
        size: "5 GB",
        per_hour: null,
        per_month: null,
        at_most: false,
        says: "End it where it was started.",
      },
    ],
    per_hour: 0,
    per_month: 0,
    not_priced: 1,
    looked_in: ["us-west-2 of main"],
    not_seen: [{ what: "eu-west-1 of main", why: { cause: "unreachable", message: "No answer came.", fix: "Try again." } }],
    problems: [],
    at_least: true,
  };
  const text = draw(<StillBilling page={page} />, ["still-billing"], said);
  for (const words of ["snap-1 snapshot not known not known 5 GB", "at least $0.00", "Looked in us-west-2 of main, and", "there may be more eu-west-1 of main : No answer came. Try again."]) expect(text).toContain(words);
});

const cannot = (title: string) => ({ cause: "unsupported", message: `anyrig cannot use ${title} yet`, fix: "Update anyrig." });

test("a trouble is told once for each account, and what a provider cannot do is a quiet note", () => {
  const silent = { cause: "unreachable", message: "No answer came.", fix: "Try again." };
  const troubled = (account: string, problem: Comparison["problem"]) =>
    row({ account, state: "cannot", word: "cannot tell", says: problem?.message ?? "", fix: problem?.fix ?? null, problem });
  const said = {
    ...bills(row({})),
    accounts: [troubled("gpu", cannot("Vast.ai")), troubled("spare", cannot("Akash")), troubled("main", silent)],
  };
  const text = draw(<Bill page={page} />, ["bills", ""], said);
  for (const { message } of [cannot("Vast.ai"), cannot("Akash"), silent]) expect(text.split(message)).toHaveLength(2);
  expect(text.split("Update anyrig.")).toHaveLength(2);
  expect(text).toContain("gpu : anyrig cannot use Vast.ai yet spare : anyrig cannot use Akash yet Update anyrig.");
  const box = (why: typeof silent) => renderToStaticMarkup(<AccountTroubles head="No answer" troubles={[["gpu", why]]} />);
  expect(box(cannot("Vast.ai"))).not.toContain("bg-bad-soft");
  expect(box(silent)).toContain("bg-bad-soft");
});

test("a report ends with the service's own total", () => {
  const line = { name: "loom", server: null, kept_id: null, servers: 2, kept: 0, seconds: 9000, idle: null, waiting: null, cost: 5_000_000, kept_cost: 0, at_least: false, before: null, units: [], billed: null };
  const said: Report = {
    from: "2026-12-01T00:00:00Z",
    to: "2027-01-01T00:00:00Z",
    zone: "UTC",
    by: "project",
    rows: [line],
    total: { ...line, name: "", cost: 7_000_000 },
    at_least: false,
  };
  const text = draw(<Reports page={page} />, ["report", "", "project", "cost"], said);
  expect(text).toContain("loom 2 2h 30m $5.00 All together 2 2h 30m $7.00");
  expect(text).toContain("stood idle is not known");
  // What nobody saw is said, and what is paid in units shows no dollars.
  const units = [{ unit: "compute units", amount: "7.2", at_least: false, text: "7.2 compute units" }];
  const idle = { seconds: 7200, at_least: true, cost: null, units, time_words: "at least 2h 00m", cost_words: "at least 7.2 compute units" };
  const seen = { ...said, rows: [{ ...line, idle }, { ...line, name: "dark" }], total: { ...said.total, idle } };
  const shown = draw(<Reports page={page} />, ["report", "", "project", "cost"], seen);
  expect(shown).toContain("loom 2 2h 30m $5.00 at least 2h 00m at least 7.2 compute units dark 2 2h 30m $5.00 not known not known");
  expect(shown).toContain("neither as idle nor as busy");
  expect(shown).not.toContain("stood idle is not known");
});
