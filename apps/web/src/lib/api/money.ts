// What a page asks about money: the bills beside anyrig's own count, the credits, what still costs money, and the
// reports. The service adds everything up and writes every sentence, so no page works out an amount.
import { z } from "zod";
import { ask, refusal } from "./client";
import { maybe, time, usd } from "./snapshot";

/** An amount that can go either way. */
export const net = z.object({ amount: usd, is_less: z.boolean() });
export type Net = z.infer<typeof net>;

export const gap = z.object({ name: z.string(), title: z.string(), amount: net, says: z.string() });

/** A server or a kept thing. Null for `billed` when no line of the bill is about it, which is not the same as 0. */
export const thingBill = z.object({ id: z.string(), kind: z.string(), name: z.string(), counted: maybe(usd), billed: maybe(usd) });

export const comparison = z.object({
  account: z.string(),
  provider: z.string(),
  account_id: maybe(z.string()),
  zone: z.string(),
  state: z.enum(["compared", "not-final", "not-asked", "tag-not-on", "cannot"]),
  word: z.string(),
  says: z.string(),
  fix: maybe(z.string()),
  counted: usd,
  at_least: z.boolean(),
  billed: maybe(net),
  difference: maybe(net),
  gaps: z.array(gap),
  not_ours: maybe(usd),
  /** Storage and traffic that the bill gives to nobody. */
  not_told: maybe(usd),
  whole: maybe(net),
  things: z.array(thingBill),
  counted_until: maybe(time),
  read_at: maybe(time),
  question_cost: maybe(usd),
  is_fresh: z.boolean(),
  problem: maybe(refusal),
});
export type Comparison = z.infer<typeof comparison>;

export const bills = z.object({
  month: z.string(),
  title: z.string(),
  accounts: z.array(comparison),
  asked_for: usd,
  /** What asking all of them again would cost. */
  next_question: usd,
  due_question: usd,
});
export type Bills = z.infer<typeof bills>;

const rate = z.object({ each: usd, from: z.string(), as_of: maybe(z.string()) });

/** An amount in its own unit. `text` has the rate beside the dollars, so a page shows that and nothing shorter. */
export const shown = z.object({
  amount: z.string(),
  unit: z.string(),
  dollars: maybe(usd),
  worth: maybe(rate),
  text: z.string(),
});

export const credit = z.object({
  id: z.string(),
  name: z.string(),
  source: z.enum(["provider", "entered"]),
  state: z.string(),
  left: shown,
  at_most: z.boolean(),
  first: maybe(shown),
  per_hour: maybe(shown),
  lasts_seconds: maybe(z.number()),
  expires: maybe(time),
  expires_on: maybe(z.string()),
  is_about: z.boolean(),
  expires_text: z.string(),
  expiring: maybe(shown),
  days_left: maybe(z.number()),
  only_for: z.array(z.string()),
});
export type Credit = z.infer<typeof credit>;

export const accountCredits = z.object({
  account: z.string(),
  provider: z.string(),
  credits: z.array(credit),
  says: z.string(),
  read_at: maybe(time),
  problem: maybe(refusal),
});

export const credits = z.object({ accounts: z.array(accountCredits), warnings: z.array(z.string()) });
export type Credits = z.infer<typeof credits>;

export const creditChanged = z.object({
  id: z.string(),
  account: z.string(),
  name: z.string(),
  is_there: z.boolean(),
  says: z.string(),
});

export const thing = z.object({
  kind: z.string(),
  /** The provider's own ID, and the record of what this computer keeps. */
  id: maybe(z.string()),
  record: maybe(z.string()),
  name: maybe(z.string()),
  account: z.string(),
  region: z.string(),
  whose: z.string(),
  project: maybe(z.string()),
  state: z.string(),
  since: maybe(time),
  bytes: maybe(z.number()),
  size: maybe(z.string()),
  per_hour: maybe(usd),
  per_month: maybe(usd),
  at_most: z.boolean(),
  says: z.string(),
});
export type Thing = z.infer<typeof thing>;

export const stillBilling = z.object({
  things: z.array(thing),
  per_hour: usd,
  per_month: usd,
  /** How many have no known price. They are in no sum. */
  not_priced: z.number(),
  /** What answered. Nobody looked into any other region. */
  looked_in: z.array(z.string()),
  /** Where nobody could look, each with its reason. */
  not_seen: z.array(z.object({ what: z.string(), why: refusal })),
  problems: z.array(refusal),
  at_least: z.boolean(),
});
export type StillBilling = z.infer<typeof stillBilling>;

/** What was used of units that are no dollars. */
const unitsUsed = z.object({ unit: z.string(), amount: maybe(z.string()), at_least: z.boolean(), text: z.string() });

export const reportRow = z.object({
  name: z.string(),
  server: maybe(z.string()),
  kept_id: maybe(z.string()),
  servers: z.number(),
  /** How many buckets, snapshots and images were there. */
  kept: z.number(),
  seconds: z.number(),
  /** The part of that time in which they did nothing. Null means that nobody knows it, and never that it is 0. */
  idle: maybe(
    z.object({
      seconds: z.number(),
      at_least: z.boolean(),
      cost: maybe(usd),
      units: z.array(unitsUsed),
      /** The words of every face, such as `at least 212h 10m`. */
      time_words: z.string(),
      cost_words: z.string(),
    }),
  ),
  /** The part of that time in which they waited in a pool. That is not idle, and it costs. */
  waiting: maybe(z.object({ seconds: z.number(), cost: usd, price_per_hour: usd, text: z.string() })),
  cost: usd,
  /** The part of the cost for what is kept. */
  kept_cost: usd,
  at_least: z.boolean(),
  before: maybe(usd),
  units: z.array(unitsUsed),
  billed: maybe(net),
});
export type ReportRow = z.infer<typeof reportRow>;

export const report = z.object({
  from: time,
  to: time,
  zone: z.string(),
  by: z.string(),
  rows: z.array(reportRow),
  total: reportRow,
  at_least: z.boolean(),
});
export type Report = z.infer<typeof report>;

export const saved = z.object({ name: z.string(), content: z.string() });

/** `kept` asks no provider. The other two may, and `again` always does. */
export type Asking = "kept" | "if-old" | "again";

/** Every text as it was picked. An empty one means the service's own default. */
export interface ReportSearch {
  month: string;
  by: string;
  /** Which rows come first, such as `idle`. */
  sort: string;
  rows?: string;
  format?: string;
}

/** What a person typed, as it stands there. The service reads it. */
export interface NewCredit {
  account: string;
  name: string;
  amount: string;
  unit: string;
  expires: string;
}

/** `agreed` is the price that the person saw and said yes to. The service refuses a question that costs more. */
export const readBills = (month: string, asking: Asking, agreed: number, signal?: AbortSignal) =>
  ask({ path: "/api/bill", body: { month: month || null, ask: asking, agreed }, result: bills, signedIn: true, signal });

export const readCredits = (asking: Asking, signal?: AbortSignal) =>
  ask({ path: "/api/credits/read", body: { ask: asking }, result: credits, signedIn: true, signal });

export const addCredit = (typed: NewCredit) =>
  ask({ path: "/api/credits/add", body: typed, result: creditChanged, signedIn: true });

export const removeCredit = (id: string) =>
  ask({ path: "/api/credits/remove", body: { id }, result: creditChanged, signedIn: true });

export const readStillBilling = (signal?: AbortSignal) =>
  ask({ path: "/api/still-billing", body: {}, result: stillBilling, signedIn: true, signal });

export const readReport = (search: ReportSearch, signal?: AbortSignal) =>
  ask({ path: "/api/report", body: search, result: report, signedIn: true, signal });

export const reportFile = (search: ReportSearch) =>
  ask({ path: "/api/report/file", body: search, result: saved, signedIn: true });
