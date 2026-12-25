// The catalog: where the accounts can rent, what a type cost, and where a job should run. It starts nothing.
import { z } from "zod";
import { ask, refusal } from "./client";
import { maybe, time, usd } from "./snapshot";

const capacity = z.enum(["on-demand", "spot"]);

export const cheapGpu = z.object({ server_type: z.string(), gpus: z.string(), price_per_hour: usd, price: z.string() });

export const region = z.object({
  account: z.string(),
  provider: z.string(),
  name: z.string(),
  place: maybe(z.string()),
  country: maybe(z.string()),
  /** Null when the provider does not say it. */
  is_on: maybe(z.boolean()),
  on: z.string(),
  is_home: z.boolean(),
  /** Null when nobody ever asked for the types there. */
  types: maybe(z.number()),
  types_text: z.string(),
  cheapest_gpu: maybe(cheapGpu),
  cheapest_gpu_text: z.string(),
  age: maybe(z.string()),
});
export type Region = z.infer<typeof region>;

export const askedRegions = z.object({
  account: z.string(),
  provider: z.string(),
  regions: z.number(),
  as_of: maybe(time),
  age: maybe(z.string()),
  problem: maybe(refusal),
});

export const regions = z.object({ regions: z.array(region), asked: z.array(askedRegions) });
export type Regions = z.infer<typeof regions>;

export const priceView = z.object({
  account: z.string(),
  provider: z.string(),
  region: z.string(),
  now: maybe(usd),
  now_text: z.string(),
  lowest: maybe(usd),
  lowest_text: z.string(),
  highest: maybe(usd),
  highest_text: z.string(),
  /** The highest price of each day, the oldest first. Null for a day that nobody saw. */
  line: z.array(maybe(usd)),
  source: z.enum(["provider", "seen"]),
  since: maybe(time),
  taken_back: z.string(),
});
export type PriceView = z.infer<typeof priceView>;

export const prices = z.object({
  what: z.string(),
  capacity,
  days: z.number(),
  prices: z.array(priceView),
  problems: z.array(z.object({ account: z.string(), problem: refusal })),
});
export type Prices = z.infer<typeof prices>;

export const machine = z.object({
  name: z.string(),
  account: maybe(z.string()),
  provider: maybe(z.string()),
  region: maybe(z.string()),
  server_type: maybe(z.string()),
  capacity: maybe(capacity),
  /** What the provider says of a stranger's machine. */
  host: maybe(z.string()),
  /** What an hour still costs after its own end, until anyrig deletes it. */
  after_end_per_hour: maybe(usd),
});
export type Machine = z.infer<typeof machine>;

export const alternative = z.object({
  machine,
  expected: maybe(usd),
  most: usd,
  says: z.string(),
  command: maybe(z.string()),
});

export const skipped = z.object({ machine, expected: maybe(usd), why: z.string() });
export type Skipped = z.infer<typeof skipped>;

export const chosen = z.object({
  machine,
  expected: maybe(usd),
  most: maybe(usd),
  /** All of it in one sentence, in the program's words. */
  reason: z.string(),
  why: z.string(),
  paid_by: maybe(z.string()),
  /** The reservation that pays for it already, when it goes into a free place there. */
  paid_already: maybe(z.string()),
  /** Whether the same machine on demand takes its place when it is a Spot server that is gone by the start. */
  falls_back: z.boolean(),
  command: maybe(z.string()),
  next: maybe(alternative),
  left_out: z.object({
    counts: z.record(z.string(), z.number()),
    cheapest: z.array(skipped),
    accounts: z.array(z.object({ account: z.string(), why: z.string(), says: z.string(), fix: z.string() })),
  }),
  /** The person's own servers. They stand beside every choice, and anyrig starts none of them. */
  own_servers: z.array(z.object({ name: z.string(), price_per_hour: maybe(usd), price: z.string() })),
  notes: z.array(z.string()),
  time: z.string(),
});
export type Chosen = z.infer<typeof chosen>;

export interface PriceSearch {
  what: string;
  region?: string;
  capacity?: z.infer<typeof capacity>;
  refresh?: boolean;
}

export interface JobSearch {
  need?: string;
  server_type?: string;
  /** A name, or `any`. */
  account?: string;
  region?: string;
  capacity?: z.infer<typeof capacity> | "any";
  time?: string;
  traffic_out?: string;
  refresh?: boolean;
}

export const listRegions = (refresh: boolean, signal?: AbortSignal) =>
  ask({ path: "/api/regions", body: { refresh }, result: regions, signedIn: true, signal });

export const listPrices = (search: PriceSearch, signal?: AbortSignal) =>
  ask({ path: "/api/prices", body: search, result: prices, signedIn: true, signal });

export const chooseMachine = (search: JobSearch, signal?: AbortSignal) =>
  ask({ path: "/api/choose", body: search, result: chosen, signedIn: true, signal });
