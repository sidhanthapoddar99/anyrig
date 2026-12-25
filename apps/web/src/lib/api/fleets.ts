// Fleets, pools and served models. The lists come from its own records, so no
// provider hears of them. What ends or starts something is one entry in those records, and the service does the
// work, also when the page is closed.
import { z } from "zod";
import { ask, refusal } from "./client";
import { maybe, time, usd } from "./snapshot";

const count = z.number().int().nonnegative();
/** With `any`, a later server may be a spot one or not, whichever is cheaper. */
const paid = z.enum(["on-demand", "spot", "any"]);

export const member = z.object({
  number: count,
  id: z.string(),
  name: z.string(),
  state: z.enum(["starting", "running", "past-its-end", "ending", "ended", "lost"]),
  price_per_hour: usd,
  proved_end: maybe(time),
  task: maybe(count),
  /** What a task left on it did not come here, so it stays until the end of the fleet. */
  holds_results: z.boolean(),
});
export type Member = z.infer<typeof member>;

export const task = z.object({
  number: count,
  words: z.array(z.string()),
  state: z.enum(["waiting", "running", "done", "failed", "lost", "given-up"]),
  server: maybe(z.string()),
  /** The background job that it is, with all that it printed. */
  job: maybe(z.string()),
  tries: count,
  code: maybe(z.number().int()),
  /** Why it is lost, or what its result lacks. */
  why: maybe(z.string()),
  ended_at: maybe(time),
});
export type Task = z.infer<typeof task>;

export const fleet = z.object({
  id: z.string(),
  name: z.string(),
  description: z.string(),
  project: maybe(z.string()),
  state: z.enum(["starting", "running", "ending", "gone"]),
  /** What holds it up. */
  why: maybe(z.string()),
  account: z.string(),
  provider: z.string(),
  region: z.string(),
  server_type: z.string(),
  paid,
  wanted: count,
  running: count,
  /** Gone before the end, and nobody asked for that. */
  lost: count,
  replaced: count,
  replaces: count,
  work: z.enum(["none", "each", "tasks"]),
  tasks: z.object({ all: count, left: count, done: count, failed: count, lost: count, given_up: count, not_here: count }),
  cost_so_far: maybe(usd),
  still_reserved: usd,
  max_usd: usd,
  price_per_hour: usd,
  end: time,
  created_at: time,
  members: z.array(member),
  task_list: z.array(task),
});
export type Fleet = z.infer<typeof fleet>;

export const pool = z.object({
  /** Null for a pool that was never turned on. */
  id: maybe(z.string()),
  name: z.string(),
  state: z.enum(["on", "turning-off", "off"]),
  why: maybe(z.string()),
  account: maybe(z.string()),
  region: maybe(z.string()),
  server_type: maybe(z.string()),
  paid,
  wanted: count,
  ready: count,
  starting: count,
  in_use: count,
  idle: z.string(),
  open: maybe(z.string()),
  /** When it turns itself off. Null while it is off. */
  end: maybe(time),
  /** After three starts in a row that gave none it starts nothing until somebody turns it on again. */
  failed: count,
  day: maybe(usd),
  spent: maybe(usd),
  spent_waiting: maybe(usd),
  price_per_hour: usd,
  waiting: z.array(z.object({ id: z.string(), name: z.string(), is_ready: z.boolean(), proved_end: maybe(time) })),
});
export type Pool = z.infer<typeof pool>;

/** What turning a pool on means. It goes back as it is with the yes, so that nothing else is agreed to. */
export const poolPlan = z.object({
  planned: z.literal(true),
  name: z.string(),
  account: z.string(),
  provider: z.string(),
  region: z.string(),
  server_type: z.string(),
  /** What each server needs, when a later one may be of another type. */
  need: maybe(z.string()),
  paid,
  ready: count,
  hours: count,
  idle: z.string(),
  open: maybe(z.string()),
  price_per_hour: usd,
  waiting_per_hour: usd,
  day: usd,
  /** After so many days it turns itself off. */
  days: count,
  /** The most that it may ever cost until then. */
  max_usd: usd,
});
export type PoolPlan = z.infer<typeof poolPlan>;

export const numbers = z.object({
  at: time,
  running: maybe(z.number()),
  waiting: maybe(z.number()),
  /** 1 is full. */
  cache: maybe(z.number()),
  prompt_tokens: maybe(z.number()),
  generation_tokens: maybe(z.number()),
});
export type Numbers = z.infer<typeof numbers>;

export const model = z.object({
  id: z.string(),
  name: z.string(),
  state: z.enum(["starting", "loading", "answering", "silent", "ending", "gone"]),
  why: maybe(z.string()),
  server: maybe(z.string()),
  server_name: maybe(z.string()),
  /** The server was there before, so it stays when the model ends. */
  on_existing_server: z.boolean(),
  provider: maybe(z.string()),
  region: maybe(z.string()),
  server_type: maybe(z.string()),
  runs: z.discriminatedUnion("kind", [
    z.object({ kind: z.literal("image"), name: z.string(), digest: maybe(z.string()), words: z.array(z.string()) }),
    z.object({ kind: z.literal("command"), words: z.array(z.string()) }),
  ]),
  address: maybe(z.string()),
  /** Whether the address leads to it now. */
  is_reachable: z.boolean(),
  key_file: maybe(z.string()),
  secrets: z.array(z.string()),
  answered_at: maybe(time),
  restarts: count,
  now: maybe(numbers),
  tokens: maybe(count),
  cost_so_far: maybe(usd),
  price_per_hour: maybe(usd),
  price_per_day: maybe(usd),
  price_per_million_tokens: maybe(usd),
  end: maybe(time),
  idle_seconds: maybe(z.number().int()),
  idle_end: maybe(time),
  warnings: z.array(z.string()),
  /** The background job that serves it, with all that it printed. */
  job: maybe(z.string()),
  /** One row a minute over the last hour. Empty in a list. */
  samples: z.array(numbers),
});
export type Model = z.infer<typeof model>;

const problems = z.array(refusal);
export const fleetList = z.object({ read_at: time, fleets: z.array(fleet), problems });
export const oneFleet = z.object({ read_at: time, fleet });
export const poolList = z.object({ read_at: time, pools: z.array(pool), problems });
export const modelList = z.object({ read_at: time, models: z.array(model), problems });
export const oneModel = z.object({ read_at: time, model });

export const listFleets = (signal?: AbortSignal) =>
  ask({ path: "/api/fleets", result: fleetList, signedIn: true, signal });
export const showFleet = (id: string, signal?: AbortSignal) =>
  ask({ path: `/api/fleets/${encodeURIComponent(id)}`, result: oneFleet, signedIn: true, signal });
export const endFleet = (id: string, typed: string) =>
  ask({ path: "/api/fleets/end", body: { id, typed }, result: oneFleet, signedIn: true });

export const listPools = (signal?: AbortSignal) => ask({ path: "/api/pools", result: poolList, signedIn: true, signal });
/** Asks the provider for the price, and turns nothing on. */
export const quotePool = (name: string, signal?: AbortSignal) =>
  ask({ path: "/api/pools/quote", body: { name }, result: poolPlan, signedIn: true, signal });
export const turnPoolOn = (seen: PoolPlan) =>
  ask({ path: "/api/pools/on", body: { seen }, result: poolList, signedIn: true });
export const turnPoolOff = (name: string, typed: string) =>
  ask({ path: "/api/pools/off", body: { name, typed }, result: poolList, signedIn: true });

export const listModels = (signal?: AbortSignal) =>
  ask({ path: "/api/models", result: modelList, signedIn: true, signal });
export const showModel = (id: string, signal?: AbortSignal) =>
  ask({ path: `/api/models/${encodeURIComponent(id)}`, result: oneModel, signedIn: true, signal });
export const endModel = (id: string, typed: string) =>
  ask({ path: "/api/models/end", body: { id, typed }, result: oneModel, signedIn: true });
