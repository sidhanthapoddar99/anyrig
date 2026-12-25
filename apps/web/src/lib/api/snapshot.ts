// Everything there is to show, read at one moment. The names are the service's own. Money is in
// millionths of a US dollar. A value that is null is not known, and no page shows it as zero.
import { queryOptions, skipToken } from "@tanstack/react-query";
import { z } from "zod";
import { ask, refusal } from "./client";

export const usd = z.number().int().nonnegative();
export const time = z.string().refine((text) => !Number.isNaN(Date.parse(text)));
export const maybe = <T extends z.ZodType>(type: T) => type.nullish().transform((value) => value ?? null);

/** An hour in what the account really pays with, and what one of it counted as when the server started. */
export const ownPrice = z.object({
  unit: z.string(),
  thousandths_per_hour: z.number(),
  rate: maybe(z.object({ each: usd, from: z.string(), as_of: maybe(z.string()) })).optional(),
});

/** The servers that one request started together, and the place of this one among them. */
export const together = z.object({ id: z.string(), name: z.string(), number: z.number(), asked: z.number() });

/** How a server came to its end. */
export const endedHow = z.enum(["by-itself", "by-you", "taken-back", "went-early", "not-known"]);
export type EndedHow = z.infer<typeof endedHow>;

/** What is known of a provider taking a server back. It is left out where nothing is. */
const taking = z.object({
  /** What an hour costs right now. `price_per_hour` is the most. */
  now_per_hour: maybe(usd).optional(),
  gives_notice: maybe(z.boolean()).optional(),
  /** Then it only stands still once it is taken back, and its disk bills on until anyrig ends it. */
  stands_still: z.boolean().optional(),
  notice: maybe(time).optional(),
  ended_how: maybe(endedHow).optional(),
});
const gpus = z.object({ count: z.number(), model: maybe(z.string()), memory_mib: maybe(z.number()) });

/** Null for what nobody knows. */
export const specs = z.object({
  cpus: maybe(z.number()),
  memory_mib: maybe(z.number()),
  gpus: maybe(gpus),
  arch: maybe(z.enum(["x86_64", "arm64"])),
});

const server = z.object({
  id: z.string(),
  name: z.string(),
  description: z.string(),
  project: maybe(z.string()),
  labels: z.record(z.string(), z.string()),
  provider: z.string(),
  account: maybe(z.string()),
  profile: z.string(),
  account_id: z.string(),
  region: z.string(),
  server_type: z.string(),
  capacity: z.enum(["on-demand", "spot"]),
  state: z.enum(["wanted", "pending", "proved", "ending", "gone"]),
  open: z.boolean(),
  provider_id: maybe(z.string()),
  price_per_hour: usd,
  /** Null where the account pays in dollars. */
  own_price: maybe(ownPrice),
  /** The price in words. Dollars that come from units never stand anywhere without them. */
  price: z.string(),
  created_at: time,
  started_at: maybe(time),
  proved_end: maybe(time),
  reserved_end: time,
  /** Since when its provider no longer shows that it runs. Only from one that ends itself by a call from inside. */
  not_running_since: maybe(time),
  gone_at: maybe(time),
  /** Nobody saw it go after its end, so `gone_at` is the latest that it can have been. */
  is_end_unknown: z.boolean(),
  /** Without ssh there is no shell on it, and everything else works as always. */
  has_ssh: z.boolean(),
  taking: taking.optional(),
  cost_so_far: maybe(usd),
  /** The same in words, with the units that it used. */
  cost: maybe(z.string()),
  most_it_can_cost: maybe(usd),
  /** What is set aside and not spent yet. Null for a server that is gone, and "not known" for an open one. */
  still_reserved: maybe(usd),
  requester: z.string(),
  mine: z.boolean(),
  group: maybe(together),
  /** Whether a job started it, and ends it once its work is done. */
  is_of_a_job: z.boolean(),
  /** The fleet, the pool or the model that it was started for. */
  started_for: maybe(
    z.object({ what: z.enum(["fleet", "pool", "model"]), id: z.string(), name: z.string(), given_at: maybe(time) }),
  ),
  /** Why it ran there, when anyrig chose the place. */
  chosen_because: maybe(z.string()),
});

/** The servers with one value of the label `group`, of which one at least may still bill. */
const group = z.object({
  name: z.string(),
  servers: z.array(z.string()),
  open_servers: z.number(),
  /** Null when they do not all come from one request. */
  asked: maybe(z.number()),
  price_per_hour: usd,
  cost_so_far: maybe(usd),
  most_it_can_cost: maybe(usd),
  first_end: time,
});

/** A bucket, a snapshot or an image. It bills until it is gone. */
export const kept = z.object({
  id: z.string(),
  what: z.enum(["bucket", "snapshot", "image"]),
  name: z.string(),
  project: maybe(z.string()),
  labels: z.record(z.string(), z.string()),
  provider: z.string(),
  account: maybe(z.string()),
  profile: z.string(),
  account_id: z.string(),
  region: z.string(),
  state: z.enum(["wanted", "making", "ready", "ending", "gone"]),
  open: z.boolean(),
  provider_id: maybe(z.string()),
  /** The server that it came from. */
  of: maybe(z.string()),
  use_for: maybe(z.enum(["files", "saves"])),
  created_at: time,
  delete_on: time,
  is_past: z.boolean(),
  is_soon: z.boolean(),
  /** Whether anyrig deletes it at that date. */
  goes_at_its_date: z.boolean(),
  /** Null while nobody has read its size. Its cost then comes from `counts_as`. */
  bytes: maybe(z.number()),
  counts_as: z.number(),
  read_at: maybe(time),
  size_is_most: z.boolean(),
  per_gib_month: usd,
  per_month: usd,
  cost_so_far: usd,
  arch: maybe(z.string()),
  disk_gib: maybe(z.number()),
  built: maybe(
    z.object({ list_name: z.string(), recipe: z.string(), is_tried: z.boolean(), setup_seconds: maybe(z.number()) }),
  ),
  gone_at: maybe(time),
});

const run = z.object({
  id: z.string(),
  server: z.string(),
  server_name: maybe(z.string()),
  project: maybe(z.string()),
  name: z.string(),
  command: z.array(z.string()),
  folder: maybe(z.string()),
  started_at: time,
  ended_at: maybe(time),
  exit_code: maybe(z.number().int()),
  /** `own` for one of the person's own servers. */
  provider: z.string(),
  requester: z.string(),
  /** When the server ends it, because somebody gave it a limit. */
  ends_at: maybe(time),
  ended_by: maybe(z.enum(["limit", "stop", "restart", "not-seen"])),
  /** Nobody follows it any more, and it may still run. */
  may_still_run: z.boolean(),
  /** By the person's own price, for a run on their own server. No provider bills it. */
  cost: maybe(usd),
  stdout: maybe(z.string()),
  stderr: maybe(z.string()),
  /** Whether there are samples of what its server did meanwhile. */
  is_sampled: z.boolean(),
});

const copy = z.object({
  id: z.string(),
  server: z.string(),
  server_name: maybe(z.string()),
  project: maybe(z.string()),
  direction: z.enum(["push", "pull"]),
  from: z.string(),
  to: z.string(),
  files: maybe(z.number().nonnegative()),
  bytes: maybe(z.number().nonnegative()),
  outcome: maybe(z.enum(["whole", "broken-off", "not-known"])),
  started_at: time,
  ended_at: maybe(time),
});

const share = z.object({ name: z.string(), servers: z.number(), seconds: z.number(), cost: usd });

const spending = z.object({
  zone: z.string(),
  today: usd,
  month: usd,
  per_hour: usd,
  still_reserved: usd,
  /** The part of `month` that is for buckets, snapshots and images, and what they cost together in a month. */
  kept_month: usd,
  kept_per_month: usd,
  /** Something kept cannot be read, so both can be more than that. */
  kept_at_least: z.boolean(),
  days: z.array(z.object({ date: z.string(), cost: usd })),
  by_account: z.array(share),
  by_project: z.array(share),
  at_least: z.boolean(),
  /** The same for `per_hour` and `still_reserved`. */
  open_at_least: z.boolean(),
});

/** One cap that can be set. The day is the last 24 hours and not since midnight, unlike `spending.today`. */
const limit = z.object({
  account: maybe(z.string()),
  /** The project whose own file sets this cap. It counts the project's servers in all accounts. */
  project: maybe(z.string()),
  span: z.enum(["day", "month"]),
  cap: maybe(usd),
  used: usd,
  reserved: usd,
  left: maybe(usd),
  at_least: z.boolean(),
});

/** A cap in an account's own unit. The amounts are the service's own words, such as `1,520`, and no dollars. */
const units = z.object({
  account: z.string(),
  unit: maybe(z.string()),
  cap: maybe(z.string()),
  used: z.string(),
  reserved: z.string(),
  left: maybe(z.string()),
  at_least: z.boolean(),
});

const account = z.object({
  name: z.string(),
  provider: z.string(),
  profile: z.string(),
  region: maybe(z.string()),
  default: z.boolean(),
  today: usd,
  month: usd,
  open_servers: z.number(),
});

/** One of the person's own servers. What it said about itself is as old as `checked_at`. */
const ownServer = z.object({
  id: maybe(z.string()),
  name: z.string(),
  state: z.enum([
    "reachable",
    "not-reachable",
    "another-host-key",
    "login-refused",
    "not-asked",
    "not-confirmed",
    "not-in-the-file",
  ]),
  /** The command to type next. No page does it, because a host key has to be compared. */
  next: maybe(z.string()),
  ssh: maybe(z.string()),
  description: z.string(),
  /** Null when the person set none, and then it is free. */
  price_per_hour: maybe(usd),
  host_key_fingerprint: maybe(z.string()),
  asked_at: maybe(time),
  checked_at: maybe(time),
  system: maybe(z.string()),
  specs: maybe(specs),
  has: maybe(z.string()),
  free_memory_mib: maybe(z.number()),
  free_disk_mib: maybe(z.number()),
  load_percent: maybe(z.number()),
  tools_missing: maybe(z.array(z.string())),
  clock_off_seconds: maybe(z.number()),
  folder: maybe(z.string()),
  via: maybe(z.string()),
  tunnel: maybe(z.string()),
  open_runs: z.number(),
  seconds_used: maybe(z.number()),
  /** By the person's own price. It is in no total and in no cap. */
  cost: maybe(usd),
});

const field = z.intersection(
  z.object({
    key: z.string(),
    title: z.string(),
    what: z.string(),
    /** The ID of the settings page it stands on, and its heading there. */
    page: z.string(),
    group: z.string(),
    value: z.unknown(),
    default: z.unknown(),
    line: maybe(z.number()),
  }),
  z.discriminatedUnion("is", [
    z.object({ is: z.literal("switch") }),
    z.object({ is: z.literal("choice"), of: z.array(z.string()) }),
    z.object({ is: z.literal("hours"), most: z.number() }),
    z.object({ is: z.literal("minutes"), least: z.number(), most: z.number() }),
    z.object({ is: z.literal("dollars") }),
    z.object({ is: z.literal("account") }),
  ]),
);

/** The project file in force: `anyrig.toml` in the folder where anyrig was started, or above it. */
export const project = z.object({
  file: z.string(),
  name: z.string(),
  /** The only ones that a start may use. Empty allows none. */
  providers: z.array(z.string()),
  region: maybe(z.string()),
  /** The image that a server starts from, by its name in the person's own list. */
  image: maybe(z.string()),
  day: maybe(usd),
  hours: maybe(z.number()),
  labels: z.record(z.string(), z.string()),
});

const setting = z.object({ key: z.string(), value: z.unknown(), line: maybe(z.number()), money: z.boolean() });

/** The background service that watches the servers. No server's end depends on it. */
const service = z.object({
  runs: z.boolean(),
  says: z.string(),
  /** What a person should know: servers are open and it does not run. */
  note: maybe(z.string()),
  process: maybe(z.number()),
  version: maybe(z.string()),
  started_at: maybe(time),
  ended_at: maybe(time),
  page: maybe(z.string()),
  log: z.string(),
  work: z.array(
    z.object({ title: z.string(), last: maybe(time), next: maybe(time), says: z.string(), is_well: z.boolean() }),
  ),
});

/** Something worth a word, although nothing is wrong. */
const notice = z.object({
  id: z.string(),
  message: z.string(),
  fix: z.string(),
  account: maybe(z.string()),
  server: maybe(z.string()),
  /** Its address in the menu, such as `spending/credits`. */
  page: maybe(z.string()),
  since: maybe(time),
});

export const snapshot = z.object({
  read_at: time,
  service,
  computer: z.object({
    id: z.string(),
    name: z.string(),
    system: z.string(),
    processor: z.string(),
    version: z.string(),
    newer: maybe(z.string()),
    home: z.string(),
  }),
  servers: z.array(server),
  /** More than `servers` holds when the record of one cannot be read. */
  open_servers: z.number(),
  /** What waiting costs, for each pool that has servers ready. */
  waiting: z.array(
    z.object({ pool: z.string(), servers: z.array(z.string()), price_per_hour: usd, since: time, text: z.string() }),
  ),
  groups: z.array(group),
  runs: z.array(run),
  copies: z.array(copy),
  kept: z.array(kept),
  spending,
  limits: z.array(limit),
  units: z.array(units),
  providers: z.array(z.object({ name: z.string(), title: z.string(), built: z.boolean(), tried: z.boolean() })),
  accounts: z.array(account),
  own_servers: z.array(ownServer),
  settings: z.object({ file: z.string(), fields: z.array(field), in_force: z.array(setting) }),
  project: maybe(project),
  problems: z.array(refusal.extend({ server: maybe(z.string()) })),
  /** What is worth a word although nothing is wrong, such as a server that does nothing or a credit that expires. */
  notices: z.array(notice),
});

export type Snapshot = z.infer<typeof snapshot>;
export type Problem = Snapshot["problems"][number];
export type Notice = z.infer<typeof notice>;
export type Server = z.infer<typeof server>;
export type Group = z.infer<typeof group>;
export type Kept = z.infer<typeof kept>;
export type Run = z.infer<typeof run>;
export type Copy = z.infer<typeof copy>;
export type Spending = z.infer<typeof spending>;
export type Share = z.infer<typeof share>;
export type Limit = z.infer<typeof limit>;
export type Units = z.infer<typeof units>;
export type Account = z.infer<typeof account>;
export type OwnServer = z.infer<typeof ownServer>;
export type Field = z.infer<typeof field>;
export type Project = z.infer<typeof project>;
export type Setting = z.infer<typeof setting>;
export type Work = Snapshot["service"]["work"][number];

/** Nobody asks for it: the service tells it whenever something changed. */
export const snapshotQuery = queryOptions<Snapshot>({
  queryKey: ["snapshot"],
  queryFn: skipToken,
  enabled: false,
});

/** Changes one setting, or takes it back to its default with null. Answers with everything as it is now. */
export const changeSetting = (key: string, value: unknown) =>
  ask({ path: "/api/settings", body: { key, value }, result: snapshot, signedIn: true });
