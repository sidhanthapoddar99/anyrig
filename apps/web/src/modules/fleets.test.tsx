// Fleets, pools and served models: what a page says of them, and what it never leaves out.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { type Fleet, type Model, type Page, type Pool, type PoolPlan, type Snapshot, snapshotQuery } from "@/lib/api";
import { FleetPage } from "./fleet";
import { ModelPage } from "./model";
import { Waits } from "./overview/components/waits";
import { Plan, Pools } from "./pools";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => <a href={to}>{children}</a>,
}));

const page = { id: "any", title: "Title", question: "Question?" } as Page;
const at = "2026-12-25T16:00:00Z";
const usd = (dollars: number) => dollars * 1_000_000;

function draw(what: ReactNode, key: string[], said: unknown, snapshot: Partial<Snapshot> = {}): string {
  const client = new QueryClient();
  client.setQueryData(snapshotQuery.queryKey, { servers: [], own_servers: [], runs: [], providers: [], waiting: [], ...snapshot } as Snapshot);
  client.setQueryData(["fleets", ...key], said);
  const html = renderToStaticMarkup(<QueryClientProvider client={client}>{what}</QueryClientProvider>);
  return html.replace(/<[^>]+>/g, " ").replaceAll("\u00a0", " ").replace(/\s+/g, " ");
}

const fleet: Fleet = {
  id: "f1",
  name: "bench",
  description: "",
  project: null,
  state: "running",
  why: null,
  account: "work",
  provider: "fake",
  region: "us-west-2",
  server_type: "t3.small",
  paid: "spot",
  wanted: 10,
  running: 9,
  lost: 1,
  replaced: 0,
  replaces: 2,
  work: "tasks",
  tasks: { all: 100, left: 3, done: 95, failed: 1, lost: 1, given_up: 0, not_here: 1 },
  cost_so_far: null,
  still_reserved: usd(1),
  max_usd: usd(5),
  price_per_hour: usd(0.2),
  end: at,
  created_at: at,
  members: [
    { number: 1, id: "s1", name: "bench-1", state: "running", price_per_hour: usd(0.02), proved_end: at, task: 7, holds_results: true },
    { number: 2, id: "s2", name: "bench-2", state: "lost", price_per_hour: usd(0.02), proved_end: null, task: null, holds_results: false },
  ],
  task_list: [
    { number: 8, words: ["./go.sh", "b"], state: "lost", server: "s2", job: "job_8", tries: 1, code: null, why: "Its server was lost", ended_at: at },
  ],
};

test("a fleet names a lost task and a server that holds results, and a cost that nobody knows is not 0", () => {
  const text = draw(<FleetPage id="f1" />, ["fleet", "f1"], { read_at: at, fleet });
  for (const said of [
    "9 of 10 run",
    "1, and 0 replaced of at most 2",
    "3 left of 100, 1 failed, 1 lost",
    "Cost so far not known",
    "spot, so the provider may take one back",
    "it stays until the fleet ends",
    "Its server was lost",
    "job_8",
  ]) {
    expect(text).toContain(said);
  }
});

test("a fleet that is gone has no end that is still to come", () => {
  const [one, two] = fleet.members;
  const gone = { ...fleet, state: "gone" as const, members: [{ ...one!, state: "ended" as const }, two!] };
  const text = draw(<FleetPage id="f1" />, ["fleet", "f1"], { read_at: at, fleet: gone });
  expect(text.match(/ over /g)).toHaveLength(2);
  expect(text).not.toContain("not proved");
  // Only the head of the column is left of it.
  expect(text.match(/ Ends /g)).toHaveLength(1);
});

const pool: Pool = {
  id: "p1",
  name: "ci",
  state: "on",
  why: "Three starts in a row gave no server",
  account: "work",
  region: "us-west-2",
  server_type: "c7i.2xlarge",
  paid: "on-demand",
  wanted: 2,
  ready: 1,
  starting: 0,
  in_use: 1,
  idle: "30m",
  open: null,
  end: at,
  failed: 3,
  day: usd(10),
  spent: null,
  spent_waiting: null,
  price_per_hour: usd(0.36),
  waiting: [],
};

test("a pool says what waiting costs and why it starts nothing", () => {
  const text = draw(<Pools page={page} />, ["pools"], { read_at: at, pools: [pool], problems: [] });
  for (const said of ["Three starts in a row gave no server", "1 of 2", "$0.36", "not known of at most $10.00", "Agree again", "Turn off"]) {
    expect(text).toContain(said);
  }
  expect(draw(<Pools page={page} />, ["pools"], { read_at: at, pools: [], problems: [] })).toContain("No pool is described");
});

test("before a pool is turned on, its whole price until its end is in sight", () => {
  const plan: PoolPlan = {
    planned: true,
    name: "ci",
    account: "work",
    provider: "fake",
    region: "us-west-2",
    server_type: "c7i.2xlarge",
    need: "cpus=8",
    paid: "on-demand",
    ready: 2,
    hours: 2,
    idle: "30m",
    open: null,
    price_per_hour: usd(0.36),
    waiting_per_hour: usd(0.72),
    day: usd(10),
    days: 7,
    max_usd: usd(70),
  };
  const text = draw(<Plan plan={plan} />, [], null);
  for (const said of ["up to $10.00 in 24 hours", "$0.72 an hour", "after 7 days", "$70.00 until then", "has cpus=8"]) {
    expect(text).toContain(said);
  }
});

test("the first page says for each pool what its waiting servers cost", () => {
  const waiting = [{ pool: "ci", servers: ["a", "b"], price_per_hour: usd(0.72), since: at, text: "2 servers wait in pool ci for $0.72/h" }];
  expect(draw(<Waits />, [], null, { waiting })).toContain("2 servers wait in pool ci for $0.72/h.");
  expect(draw(<Waits />, [], null)).toBe("");
});

test("a model that is not reachable is told from one that does not answer, and its key never stands there", () => {
  const model: Model = {
    id: "m1",
    name: "chat",
    state: "answering",
    why: null,
    server: "s1",
    server_name: "chat",
    on_existing_server: false,
    provider: "fake",
    region: "us-west-2",
    server_type: "g6.xlarge",
    runs: { kind: "image", name: "vllm/vllm-openai", digest: null, words: ["--model", "a/b"] },
    address: "http://127.0.0.1:41234/v1",
    is_reachable: false,
    key_file: "/home/sample/.anyrig/keys/chat",
    secrets: ["HF_TOKEN"],
    answered_at: at,
    restarts: 0,
    now: null,
    tokens: null,
    cost_so_far: usd(1),
    price_per_hour: usd(0.8),
    price_per_day: usd(19.2),
    price_per_million_tokens: null,
    end: at,
    idle_seconds: null,
    idle_end: null,
    warnings: ["It ends within the half hour"],
    job: "job_1",
    samples: [],
  };
  const text = draw(<ModelPage id="m1" />, ["model", "m1"], { read_at: at, model });
  for (const said of ["The way to it is closed now", "anyrig models show chat --key", "HF_TOKEN", "It ends within the half hour", "anyrig jobs output job_1", "Requests not known"]) {
    expect(text).toContain(said);
  }
});
