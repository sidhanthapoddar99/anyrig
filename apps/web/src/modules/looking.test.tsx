// The pages that ask the providers and change nothing, and what a project file changes on the others.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, expect, test, vi } from "vitest";
import { type Checked, type Held, type Listing, type Page, type Project, type Snapshot, snapshotQuery, start } from "@/lib/api";
import { EMPTY } from "@/lib/start-fields";
import { CloudAccounts } from "./cloud-accounts";
import { Limits } from "./limits";
import { OnTheAccounts } from "./on-the-accounts";
import { ProjectFile } from "./project-file";
import { Quotas } from "./quotas";
import { Reserved } from "./reserved";
import { Start } from "./start";
import { Types } from "./types";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => <a href={to}>{children}</a>,
  useSearch: () => ({}),
  useNavigate: () => () => undefined,
}));
afterEach(() => vi.unstubAllGlobals());

const page = { id: "any", title: "Title", question: "Question?" } as Page;
const loom: Project = {
  file: "/code/loom/anyrig.toml",
  name: "loom",
  providers: ["aws"],
  region: "us-east-1",
  image: null,
  day: 5_000_000,
  hours: 4,
  labels: { team: "red" },
};
const cap = (project: string | null, dollars: number) => ({
  account: null,
  project,
  span: "day",
  cap: dollars * 1_000_000,
  used: 0,
  reserved: 0,
  left: dollars * 1_000_000,
  at_least: false,
});
const home = (more: Partial<Snapshot> = {}) =>
  ({
    servers: [{ id: "srv-1", name: "loom-bench" }],
    limits: [cap(null, 40)],
    providers: [
      { name: "aws", title: "AWS", built: true, tried: false },
      { name: "vast", title: "Vast.ai", built: false, tried: false },
    ],
    accounts: [{ name: "main", provider: "aws", profile: "p", region: "us-west-2", default: true, open_servers: 0 }],
    settings: { file: "/config.toml", fields: [], in_force: [] },
    project: null,
    problems: [],
    service: { runs: true, says: "It runs", log: "/home/me/.anyrig/service/log", work: [] },
    notices: [],
    units: [],
    ...more,
  }) as unknown as Snapshot;

function html(what: ReactNode, snapshot: Snapshot, said: [string[], unknown][] = []): string {
  const client = new QueryClient();
  client.setQueryData(snapshotQuery.queryKey, snapshot);
  for (const [name, answer] of said) client.setQueryData(["look", ...name], answer);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{what}</QueryClientProvider>);
}
const words = (text: string) =>
  text
    .replace(/<[^>]+>/g, " ")
    .replaceAll("\u00a0", " ")
    .replaceAll("&#x27;", "'")
    .replace(/\s+/g, " ");
const draw = (...given: Parameters<typeof html>) => words(html(...given));

const type = (server_type: string, more: Partial<Listing["types"][number]>) => ({
  account: "main",
  provider: "aws",
  region: "us-west-2",
  server_type,
  capacity: "on-demand" as const,
  price_per_hour: 1,
  now_per_hour: null,
  price: "$0.10/h",
  specs: { cpus: 2, memory_mib: 4096, gpus: null, arch: null },
  has: { cpus: "2", memory: "4 GiB", gpus: "not known", arch: "not known", all: "2 CPUs, 4 GiB" },
  traffic_out_per_gib: null,
  until: null,
  host: null,
  after_end_per_hour: null,
  distance_km: null,
  old: null,
  ...more,
});
const lapsed = { cause: "login-expired", message: "The login has expired", fix: "Log in again" };
const listing = {
  types: [type("t3.a", {}), type("t3.b", { capacity: "spot", price: "$0.03/h" })],
  asked: [
    { account: "main", provider: "aws", region: "us-west-2", types: 2, as_of: null, age: "3h 10m", is_fresh: true, problem: null },
    { account: "lab", provider: "aws", region: null, types: 0, as_of: null, age: null, is_fresh: false, problem: lapsed },
  ],
};

test("the types show what nobody knows, and which account has no list", () => {
  const text = draw(<Types page={page} />, home(), [[["types", ""], listing]]);
  expect(text).toContain("t3.a 2 4 GiB not known not known $0.10/h main");
  expect(text).toContain("t3.b 2 4 GiB not known not known $0.03/h spot main");
  expect(text).toContain("main: 2 types in us-west-2, the list is 3h 10m old");
  expect(text).toContain("lab has no list. The login has expired Log in again");
  expect(draw(<Types page={page} />, home({ accounts: [] }))).toContain("Nobody was asked");
});

const thing = (more: Partial<Held>): Held => ({
  kind: "server",
  id: "i-1",
  name: "loom-bench",
  whose: "ours",
  whose_text: "",
  server: "srv-1",
  project: null,
  region: "us-west-2",
  server_type: "t3.a",
  state: "running",
  started_at: null,
  bytes: null,
  price_per_hour: null,
  planned_end: null,
  ...more,
});

test("everything on the accounts is only for looking, whoever started it", () => {
  const things = [
    thing({}),
    // Its tag names the record of a server here, and it is not that server.
    thing({ id: "i-2", whose: "copied-tag" }),
    thing({ id: "i-3", name: "web", whose: "somebody-else", server: null }),
    thing({ id: "vol-4", name: null, kind: "disk", server_type: null, whose: "other-anyrig", server: null }),
  ];
  const said = [
    { account: "main", provider: "aws", regions: ["us-west-2"], unseen: [], things, problem: null },
    { account: "half", provider: "aws", regions: ["us-west-2"], unseen: ["eu-west-1"], things: [], problem: lapsed },
    { account: "lab", provider: "aws", regions: [], unseen: ["us-west-2"], things: [], problem: lapsed },
  ];
  const drawn = html(<OnTheAccounts page={page} />, home(), [[["everything"], said]]);
  const buttons = [...drawn.matchAll(/<button\b[^>]*>(.*?)<\/button>/g)].map((one) => one[1]);
  expect(buttons).toEqual(["Ask again"]);
  expect(drawn).not.toContain("<input");
  // Only the one that is ours leads to a page that can end it.
  expect(drawn.match(/href="\/server\/[^"]*"/g)).toEqual(['href="/server/srv-1"']);
  const text = words(drawn);
  for (const line of [
    "loom-bench i-2 a copied tag",
    "web i-3 not anyrig",
    "vol-4 another anyrig disk running",
    "lab was not seen. The login has expired",
    "main: looked in us-west-2",
    "eu-west-1 of half was not seen. The login has expired",
    "half: looked in us-west-2",
    "anyrig never ends it",
  ]) {
    expect(text).toContain(line);
  }
  expect(text).not.toContain("so nobody can tell");
});

test("an account shows whether it is ready, what is missing and how to fix it", () => {
  const call = {
    provider: "aws",
    profile: "p",
    region: "us-west-2",
    name: "searches",
    last_minute: 212,
    at_once: 50,
    each_minute: 600,
    holds_until: "2026-01-01T00:00:12Z",
    refused_at: null,
    says: "looking around waits for 12s more",
  };
  const checked: Checked = {
    account: "main",
    provider: "aws",
    title: "AWS",
    profile: "p",
    region: "us-west-2",
    state: "not-ready",
    says: "not ready",
    account_id: "123456789012",
    may_start: false,
    asked_about: "t3.nano",
    missing: [lapsed],
    calls: [call],
    sign_in: null,
  };
  const text = draw(<CloudAccounts page={page} />, home(), [[["accounts"], [checked]]]);
  expect(text).toContain("main: not ready The login opens account 123456789012.");
  expect(text).toContain("It was asked about a t3.nano, and nothing was started. The login has expired Log in again");
  expect(text).toContain("searches us-west-2 212 600 looking around waits for 12s more");
  expect(text).toContain("AWS aws Built, never tried for real");
  expect(text).toContain("Vast.ai vast Soon");
  expect(text).not.toContain("Works");
  // One that was added since they were asked.
  const added = { ...home().accounts[0], name: "new" } as Snapshot["accounts"][number];
  expect(draw(<CloudAccounts page={page} />, home({ accounts: [added] }), [[["accounts"], [checked]]])).toContain("new Default not asked");
});

const heard = { account: "main", provider: "aws", region: "us-west-2", age: "2m", old: null, problem: null };
const silent = { ...heard, account: "lab", age: null, problem: lapsed };

test("the quotas say what is close, what nobody knows and which account said nothing", () => {
  const quota = {
    account: "main",
    provider: "aws",
    region: "us-west-2",
    name: "Running On-Demand servers",
    capacity: "on-demand",
    measure: "vCPUs",
    most: 32,
    used: 28,
    used_says: "28 vCPUs",
    allowed_says: "32 vCPUs",
    percent: 87,
    is_close: true,
    more: "https://example.test/more",
  };
  const unknown = { ...quota, name: "GPUs", used: null, used_says: "not known", percent: null, is_close: false, more: null };
  const said = { quotas: [quota, unknown], asked: [heard, silent] };
  const text = draw(<Quotas page={page} />, home(), [[["quotas"], said]]);
  expect(text).toContain("Running On-Demand servers on demand 28 vCPUs 32 vCPUs 87%, close main us-west-2 The provider's page");
  expect(text).toContain("GPUs on demand not known 32 vCPUs not known main us-west-2 in the provider's console");
  expect(text).toContain("The quotas of lab are not known. The login has expired Log in again");
});

test("what is reserved says what bills unused, and never that there is none while an account is silent", () => {
  const one = {
    account: "main",
    provider: "aws",
    id: "cr-1",
    kind: "capacity reservation",
    region: "us-west-2",
    server_type: "t3.a",
    count: 2,
    free: 1,
    price_per_hour: null,
    price: "not known",
    ends: null,
    ends_says: "not known",
    is_wasted: true,
  };
  const asked = [{ ...heard, count: 1 }, { ...silent, count: null }];
  const drawn = (reserved: unknown[]) => draw(<Reserved page={page} />, home(), [[["reserved"], { reserved, asked }]]);
  expect(drawn([one])).toContain("capacity reservation cr-1 t3.a 2 1, billed unused not known not known main us-west-2");
  expect(drawn([])).toContain("The reservations of lab are not known.");
  expect(drawn([])).toContain("Nothing was seen");
  expect(drawn([])).not.toContain("No account has reserved anything");
});

test("a project file shows where it changes a start", () => {
  const inside = home({ project: loom, limits: [cap(null, 40), cap("loom", 5)] as Snapshot["limits"] });
  const form = html(<Start page={page} />, inside);
  expect(words(form)).toContain(
    "Project loom: only aws, only us-east-1, at most $5.00 in 24 hours, an end within 4 hours /code/loom/anyrig.toml",
  );
  const placeholders = [...form.matchAll(/placeholder="([^"]*)"/g)].map((one) => one[1]);
  expect(placeholders).toContain("us-east-1, the only one in loom");
  expect(placeholders).toContain("loom, from the project file");
  expect(placeholders).toContain("team=red, from the project file");
  expect(words(form)).toContain("$5.00 of $5.00, last 24 hours, project loom");
  expect(draw(<Limits page={page} />, inside)).toContain("Project loom");
  expect(draw(<ProjectFile page={page} />, inside)).toContain("Region only us-east-1");

  const outside = draw(<Start page={page} />, home());
  expect(outside).not.toContain("anyrig.toml");
  expect(draw(<ProjectFile page={page} />, home())).toContain("no program can start a server there");
});

test("a project file that cannot be used is no missing one", () => {
  const problem = { cause: "project", message: "anyrig.toml:3: host is no key", fix: "Remove it", server: null };
  const wrong = home({ problems: [problem] });
  expect(draw(<Start page={page} />, wrong)).toContain("anyrig.toml:3: host is no key Remove it");
  const text = draw(<ProjectFile page={page} />, wrong);
  expect(text).toContain("Nothing starts from this folder until that is corrected");
  expect(text).not.toContain("No project file");
});

test("a start sends back the project file that its quote named", async () => {
  const sent = vi.fn(async (_: string, { body }: { body: string }) => new Response(body));
  vi.stubGlobal("fetch", sent);
  vi.stubGlobal("localStorage", { getItem: () => "a token" });
  await start("k", EMPTY, { most: 7, project: loom, form: null }).catch(() => undefined);
  const [, request] = sent.mock.calls[0] ?? [];
  expect(JSON.parse(request?.body ?? "null")).toEqual({ key: "k", form: EMPTY, most: 7, project: loom });
});
