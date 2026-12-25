// Everything there is to show, read at one moment. The names are the service's own. Money is in
// millionths of a US dollar. A value that is null is not known, and no page shows it as zero.
import { queryOptions, skipToken } from "@tanstack/react-query";
import { z } from "zod";
import { ask, refusal } from "./client";

export const usd = z.number().int().nonnegative();
export const time = z.string().refine((text) => !Number.isNaN(Date.parse(text)));
export const maybe = <T extends z.ZodType>(type: T) => type.nullish().transform((value) => value ?? null);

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
  created_at: time,
  started_at: maybe(time),
  proved_end: maybe(time),
  reserved_end: time,
  gone_at: maybe(time),
  cost_so_far: maybe(usd),
  most_it_can_cost: maybe(usd),
  /** What is set aside and not spent yet. Null for a server that is gone, and "not known" for an open one. */
  still_reserved: maybe(usd),
  requester: z.string(),
  mine: z.boolean(),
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
  stdout: maybe(z.string()),
  stderr: maybe(z.string()),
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
  day: maybe(usd),
  hours: maybe(z.number()),
  labels: z.record(z.string(), z.string()),
});

const setting = z.object({ key: z.string(), value: z.unknown(), line: maybe(z.number()), money: z.boolean() });

export const snapshot = z.object({
  read_at: time,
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
  runs: z.array(run),
  copies: z.array(copy),
  kept: z.array(kept),
  spending,
  limits: z.array(limit),
  providers: z.array(z.object({ name: z.string(), title: z.string(), built: z.boolean(), tried: z.boolean() })),
  accounts: z.array(account),
  own_servers: z.array(
    z.object({ name: z.string(), ssh: z.string(), description: z.string(), price_per_hour: maybe(usd) }),
  ),
  settings: z.object({ file: z.string(), fields: z.array(field), in_force: z.array(setting) }),
  project: maybe(project),
  problems: z.array(refusal.extend({ server: maybe(z.string()) })),
});

export type Snapshot = z.infer<typeof snapshot>;
export type Problem = Snapshot["problems"][number];
export type Server = z.infer<typeof server>;
export type Kept = z.infer<typeof kept>;
export type Run = z.infer<typeof run>;
export type Copy = z.infer<typeof copy>;
export type Spending = z.infer<typeof spending>;
export type Share = z.infer<typeof share>;
export type Limit = z.infer<typeof limit>;
export type Account = z.infer<typeof account>;
export type Field = z.infer<typeof field>;
export type Project = z.infer<typeof project>;
export type Setting = z.infer<typeof setting>;

/** Nobody asks for it: the service tells it whenever something changed. */
export const snapshotQuery = queryOptions<Snapshot>({
  queryKey: ["snapshot"],
  queryFn: skipToken,
  enabled: false,
});

/** Changes one setting, or takes it back to its default with null. Answers with everything as it is now. */
export const changeSetting = (key: string, value: unknown) =>
  ask({ path: "/api/settings", body: { key, value }, result: snapshot, signedIn: true });
