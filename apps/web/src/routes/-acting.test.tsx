// What the pages offer for a server, and what they say about work that goes on.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { isMeant } from "@/components/act/ending";
import { WorkMark } from "@/layout/app/work-mark";
import { type Job, jobsQuery, type Page, type Server, type Snapshot, snapshotQuery } from "@/lib/api";
import { EMPTY } from "@/lib/start-fields";
import { JobPage } from "@/modules/job";
import { Overview } from "@/modules/overview";
import { ServerPage } from "@/modules/server";
import { RunningServers } from "@/modules/servers";
import { Start } from "@/modules/start";
import { leftOut } from "@/modules/start/functions/left-out";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => <a href={to}>{children}</a>,
  useSearch: () => ({}),
  useNavigate: () => () => undefined,
}));

const page = { id: "any", title: "Title", question: "Question?" } as Page;
const hour = (from: number) => new Date(Date.now() + from * 3_600_000).toISOString();
const server = (id: string, more: Partial<Server>) =>
  ({
    id,
    name: `name-${id}`,
    labels: {},
    state: "proved",
    open: true,
    mine: true,
    has_ssh: true,
    account: "work",
    provider: "fake",
    server_type: "t3.small",
    started_at: hour(-1),
    proved_end: hour(3),
    reserved_end: hour(3),
    gone_at: null,
    cost_so_far: 1,
    price_per_hour: 1,
    still_reserved: 1,
    ...more,
  }) as unknown as Server;

const home = (servers: Server[]) =>
  ({
    servers,
    open_servers: servers.length,
    runs: [],
    copies: [],
    kept: [], waiting: [],
    spending: { days: [], by_account: [], by_project: [], today: 0, month: 0, per_hour: 0, still_reserved: 0, kept_month: 0, kept_per_month: 0, kept_at_least: false },
    limits: [{ account: null, project: null, span: "day", cap: 10_000_000, used: 0, reserved: 0, left: 10_000_000 }],
    providers: [],
    accounts: [{ name: "work", region: "nowhere-1", default: true }],
    settings: { file: "/config.toml", fields: [{ key: "defaults.hours", value: 2 }], in_force: [] },
    project: null,
    computer: { newer: null },
    problems: [],
    service: { runs: true, says: "It runs", log: "/home/me/.anyrig/service/log", work: [] },
    notices: [],
    units: [],
  }) as unknown as Snapshot;

const job = (more: Partial<Job>) =>
  ({
    key: "one",
    kind: "start",
    state: "running",
    title: "Starting demo",
    servers: [],
    steps: [
      { says: "Ask the provider", state: "done" },
      { says: "Wait for ssh", state: "now" },
    ],
    notes: [],
    says: null,
    facts: [],
    failure: null,
    ...more,
  }) as Job;

function draw(what: ReactNode, snapshot: Snapshot, jobs: Job[] = []): string {
  const client = new QueryClient();
  client.setQueryData(snapshotQuery.queryKey, snapshot);
  client.setQueryData(jobsQuery.queryKey, jobs);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{what}</QueryClientProvider>);
}

const buttons = (html: string) =>
  [...html.matchAll(/<button\b[^>]*>(.*?)<\/button>/g)].map((one) => (one[1] ?? "").replace(/<[^>]+>/g, ""));

test("only a server that this computer asked for can run longer or end here", () => {
  const ours = draw(<ServerPage id="a" />, home([server("a", {})]));
  expect(buttons(ours)).toEqual(["Run longer", "Keep its disk", "End it", "Look now"]);
  // A look would keep a machine awake that only its provider reaches, so nobody offers one. It has no disk to keep.
  expect(buttons(draw(<ServerPage id="a" />, home([server("a", { has_ssh: false })])))).toEqual(["Run longer", "End it"]);
  const others = draw(<ServerPage id="a" />, home([server("a", { mine: false })]));
  expect(buttons(others)).toEqual([]);
  expect(others).toContain("Another computer asked for this server");
  expect(buttons(draw(<ServerPage id="a" />, home([server("a", { open: false, state: "gone", gone_at: hour(0) })])))).toEqual([]);

  const list = draw(<RunningServers page={page} />, home([server("a", {}), server("b", { mine: false }), server("c", {})]));
  const boxes = [...list.matchAll(/<input[^>]*type="checkbox"[^>]*>/g)].map((one) => /aria-label="([^"]*)"/.exec(one[0])?.[1]);
  // One for each of ours, and none that picks all of them.
  expect(boxes).toEqual(["Pick name-a", "Pick name-c"]);
  expect(list).toMatch(/<button[^>]*disabled=""[^>]*>End the picked ones/);
});

test("an end needs the whole word, and the ID does for a single server", () => {
  const [a, b] = ["a", "b"].map((id) => ({ id, name: "demo", server_type: "", provider: "", time_left: "" }));
  if (!a || !b) throw new Error("two");
  const one = { word: "demo", servers: [a] };
  expect(["", "dem", "Demo", "demo2"].map((typed) => isMeant(one, typed))).toEqual([false, false, false, false]);
  expect([isMeant(one, "demo "), isMeant(one, "a")]).toEqual([true, true]);
  const two = { word: "2", servers: [a, b] };
  expect([isMeant(two, "2"), isMeant(two, "a"), isMeant(two, "demo")]).toEqual([true, false, false]);
});

test("the form shows what counts when a field is empty, and starts nothing before there is a price", () => {
  const html = draw(<Start page={page} />, home([]));
  expect(html).toMatch(/<button[^>]*disabled=""[^>]*>Start it/);
  expect(html).toContain("Choose a type first.");
  const placeholders = [...html.matchAll(/placeholder="([^"]*)"/g)].map((one) => one[1]);
  expect(placeholders).toContain("2 hours, your default");
  // The place of the cap is kept free before anything is known about it.
  expect(html).toContain("$10.00 of $10.00, last 24 hours, all accounts");
  const known = { ...home([]), accounts: [] };
  expect(leftOut("region", EMPTY, known)).toBe("the account's region");
  expect(draw(<Start page={page} />, known)).toContain("You have no account yet");
});

test("work shows its steps, and what failed says whether it may still cost money", () => {
  const html = draw(<JobPage jobKey="one" />, home([]), [job({})]);
  expect(html).toMatch(/aria-current="step".*Wait for ssh/);
  expect(buttons(html)).toEqual(["Stop it"]);
  expect(draw(<JobPage jobKey="other" />, home([]), [job({})])).toContain("does not exist");

  const refusal = { cause: "unreachable", message: "fake cannot be reached", fix: "Check the network" };
  const left = { may_run: ["a"], says: "Server a may still run and cost money." };
  const failed = job({ state: "failed", title: "Starting demo failed", failure: { refusal, field: null, left } });
  const stopped = job({ state: "stopped", failure: { refusal, field: null, left: { may_run: [], says: "Gone." } } });
  const calm = draw(<JobPage jobKey="one" />, home([]), [{ ...stopped, steps: [{ says: "Wait for ssh", state: "not-done" }] }]);
  expect(calm).toContain("Gone.");
  expect(calm).not.toContain("text-bad");
  const all = home([server("a", { state: "ending" })]);
  const told = draw(<JobPage jobKey="one" />, all, [failed]);
  for (const said of [refusal.message, refusal.fix, left.says, "/server/a"]) expect(told).toContain(said);
  const overview = draw(<Overview page={page} />, all, [failed]);
  expect(overview).toContain(left.says);
  expect(overview).not.toContain("Nothing needs you");
  expect(draw(<WorkMark />, all, [failed, job({ key: "two" })])).toMatch(/\/job\/one.*1 failed.*\/job\/two.*1 at work/);
});
