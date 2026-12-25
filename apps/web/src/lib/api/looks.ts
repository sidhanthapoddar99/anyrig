// What a page asks the providers without changing anything: whether each account can be used, which types of
// server there are, and everything that costs money there.
import { z } from "zod";
import { ask, refusal } from "./client";
import { maybe, time, usd } from "./snapshot";

const gpus = z.object({ count: z.number(), model: maybe(z.string()), memory_mib: maybe(z.number()) });

/** Null for what nobody knows. */
export const specs = z.object({
  cpus: maybe(z.number()),
  memory_mib: maybe(z.number()),
  gpus: maybe(gpus),
  arch: maybe(z.enum(["x86_64", "arm64"])),
});

export const offered = z.object({
  account: z.string(),
  provider: z.string(),
  region: z.string(),
  server_type: z.string(),
  capacity: z.enum(["on-demand", "spot"]),
  /** The most that an hour can cost, which is what a cap sets aside. */
  price_per_hour: usd,
  /** What it costs now, where that is another amount. */
  now_per_hour: maybe(usd),
  price: z.string(),
  specs,
  /** The same in words. What nobody knows says so. */
  has: z.object({ cpus: z.string(), memory: z.string(), gpus: z.string(), arch: z.string(), all: z.string() }),
  traffic_out_per_gib: maybe(usd),
  /** When a stranger's machine is let no longer. */
  until: maybe(time),
  /** What the provider says of a stranger's machine. */
  host: maybe(z.string()),
  /** What an hour still costs after its own end, until anyrig deletes it. */
  after_end_per_hour: maybe(usd),
  distance_km: maybe(z.number()),
  /** How old its price is, when that is too old to trust. */
  old: maybe(z.string()),
});
export type Offered = z.infer<typeof offered>;

/** An account that was asked for its types, and what came of it. */
const asked = z.object({
  account: z.string(),
  provider: z.string(),
  region: maybe(z.string()),
  types: z.number(),
  as_of: maybe(time),
  /** How old the list is, in words. */
  age: maybe(z.string()),
  is_fresh: z.boolean(),
  problem: maybe(refusal),
});
export type Asked = z.infer<typeof asked>;

export const listing = z.object({ types: z.array(offered), asked: z.array(asked) });
export type Listing = z.infer<typeof listing>;

export const checked = z.object({
  account: z.string(),
  provider: z.string(),
  title: z.string(),
  profile: z.string(),
  region: maybe(z.string()),
  state: z.enum(["ready", "not-ready", "cannot-tell", "not-built", "not-asked"]),
  says: z.string(),
  account_id: maybe(z.string()),
  /** Null when nobody can tell. */
  may_start: maybe(z.boolean()),
  /** The type it was asked about. Nothing was started. */
  asked_about: maybe(z.string()),
  missing: z.array(refusal),
});
export type Checked = z.infer<typeof checked>;

export const held = z.object({
  kind: z.enum(["server", "disk", "address", "snapshot", "image", "bucket", "group"]),
  id: z.string(),
  name: maybe(z.string()),
  whose: z.enum(["ours", "other-anyrig", "copied-tag", "cannot-tell", "somebody-else"]),
  whose_text: z.string(),
  /** The server of this computer that it is, or belongs to. */
  server: maybe(z.string()),
  project: maybe(z.string()),
  region: z.string(),
  server_type: maybe(z.string()),
  state: z.string(),
  started_at: maybe(time),
  /** The end that its start planned. An extension does not change it. */
  planned_end: maybe(time),
});
export type Held = z.infer<typeof held>;

export const holding = z.object({
  account: z.string(),
  provider: z.string(),
  /** The regions that answered. */
  regions: z.array(z.string()),
  /** Those that gave no answer. There may be more in them. */
  unseen: z.array(z.string()),
  things: z.array(held),
  problem: maybe(refusal),
});
export type Holding = z.infer<typeof holding>;

export interface Search {
  account?: string;
  /** One, several with commas, or `any`. */
  region?: string;
  near?: string;
  sort?: "price" | "gpu-price" | "memory" | "distance";
  /** Ask everybody, also where the kept list is fresh. */
  refresh?: boolean;
  /** Such as `cpus=32,mem=64G`. */
  need?: string;
}

export const checkAccounts = (signal?: AbortSignal) =>
  ask({ path: "/api/accounts/check", body: {}, result: z.array(checked), signedIn: true, signal });

/** The types of every account, cheapest first. */
export const listTypes = (search: Search, signal?: AbortSignal) =>
  ask({ path: "/api/types", body: search, result: listing, signedIn: true, signal });

export const everything = (signal?: AbortSignal) =>
  ask({ path: "/api/everything", body: {}, result: z.array(holding), signedIn: true, signal });

/** The types that a start from here could have, cheapest first. */
export const offers = (search: Search, signal?: AbortSignal) =>
  ask({ path: "/api/start/offers", body: search, result: z.array(offered), signedIn: true, signal });
