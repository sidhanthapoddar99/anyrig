// What a page asks the providers without changing anything: whether each account can be used, which types of
// server there are, and everything that costs money there.
import { z } from "zod";
import { ask, refusal } from "./client";
import { maybe, specs, time, usd } from "./snapshot";

export const offered = z.object({
  account: z.string(),
  provider: z.string(),
  region: z.string(),
  server_type: z.string(),
  capacity: z.enum(["on-demand", "spot"]),
  /** The most that an hour can cost, which is what a cap sets aside. Null when nobody knows it. */
  price_per_hour: maybe(usd),
  /** What it costs now, where that is another amount. */
  now_per_hour: maybe(usd),
  price: z.string(),
  specs,
  /** The same in words. What nobody knows says so. */
  has: z.object({ cpus: z.string(), memory: z.string(), gpus: z.string(), arch: z.string(), all: z.string() }),
  traffic_out_per_gib: maybe(usd),
  /** What a start costs at least, however soon it ends. */
  least: maybe(usd),
  /** How many of them the account can have at once. */
  most_servers: maybe(z.number()),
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
  /** Why it is an old one, when the provider gave no new one. */
  old: maybe(z.string()),
  /** Whether it is new enough to choose from. */
  is_fresh: z.boolean(),
  problem: maybe(refusal),
  /** What else to know of the list. */
  note: maybe(z.string()),
});
export type Asked = z.infer<typeof asked>;

export const listing = z.object({ types: z.array(offered), asked: z.array(asked) });
export type Listing = z.infer<typeof listing>;

/** How many calls anyrig made with a login, for one limit that its provider publishes. */
export const called = z.object({
  provider: z.string(),
  profile: z.string(),
  region: z.string(),
  name: z.string(),
  last_minute: z.number(),
  at_once: z.number(),
  each_minute: z.number(),
  /** Until when whoever only looks is held back. A server's end never waits. */
  holds_until: maybe(time),
  refused_at: maybe(time),
  says: z.string(),
});
export type Called = z.infer<typeof called>;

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
  calls: z.array(called),
  /** The command that signs in there, for a person at a terminal. No page starts a sign-in. */
  sign_in: maybe(z.string()),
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
  /** The end that its start planned. An extension does not always change it. */
  planned_end: maybe(time),
  bytes: maybe(z.number()),
  /** As the provider says it. Null is not known, and never free. */
  price_per_hour: maybe(usd),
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
  /** Why this is an old answer, and how old. */
  old: maybe(z.string()),
});
export type Holding = z.infer<typeof holding>;

export const trouble = z.object({ name: z.string(), why: refusal });
export type Trouble = z.infer<typeof trouble>;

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

/** Asks the person's own servers how they are. The snapshot shows what they say, and this what went wrong. */
export const checkOwnServers = (signal?: AbortSignal) =>
  ask({ path: "/api/own-servers/check", body: {}, result: z.array(trouble), signedIn: true, signal });

/** The types of every account, cheapest first. */
export const listTypes = (search: Search, signal?: AbortSignal) =>
  ask({ path: "/api/types", body: search, result: listing, signedIn: true, signal });

export const everything = (signal?: AbortSignal) =>
  ask({ path: "/api/everything", body: {}, result: z.array(holding), signedIn: true, signal });

/** The types that a start from here could have, cheapest first. */
export const offers = (search: Search, signal?: AbortSignal) =>
  ask({ path: "/api/start/offers", body: search, result: z.array(offered), signedIn: true, signal });
