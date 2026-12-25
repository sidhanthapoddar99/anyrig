// What each account may have at once, and what it has paid for already. Both only look.
import { z } from "zod";
import { ask, refusal } from "./client";
import { maybe, time, usd } from "./snapshot";

export const quota = z.object({
  account: z.string(),
  provider: z.string(),
  region: z.string(),
  /** The provider's own name of it. */
  name: z.string(),
  /** Null when it counts every way to pay. */
  capacity: maybe(z.enum(["on-demand", "spot"])),
  measure: z.string(),
  most: z.number(),
  /** Null when the provider does not say it. That is not zero. */
  used: maybe(z.number()),
  used_says: z.string(),
  allowed_says: z.string(),
  percent: maybe(z.number()),
  is_close: z.boolean(),
  /** How a person asks the provider for more. anyrig never does it. */
  more: maybe(z.string()),
});
export type Quota = z.infer<typeof quota>;

/** An account that was asked, and what came of it. */
const quotasOf = z.object({
  account: z.string(),
  provider: z.string(),
  region: maybe(z.string()),
  age: maybe(z.string()),
  /** Why it is an old answer, when the provider gave no new one. */
  old: maybe(z.string()),
  problem: maybe(refusal),
});

export const quotas = z.object({ quotas: z.array(quota), asked: z.array(quotasOf) });

export const reservedOne = z.object({
  account: z.string(),
  provider: z.string(),
  id: z.string(),
  /** The provider's own word, such as `savings plan`. */
  kind: z.string(),
  /** Null when it holds in every region. */
  region: maybe(z.string()),
  /** Null when it is for more than one type. */
  server_type: maybe(z.string()),
  count: maybe(z.number()),
  /** Null when the provider does not say it. That is not zero. */
  free: maybe(z.number()),
  price_per_hour: maybe(usd),
  price: z.string(),
  ends: maybe(time),
  ends_says: z.string(),
  /** Whether it bills while nobody uses it, and has free places now. */
  is_wasted: z.boolean(),
});
export type ReservedOne = z.infer<typeof reservedOne>;

const reservedOf = quotasOf.extend({ count: maybe(z.number()) });

export const reserved = z.object({ reserved: z.array(reservedOne), asked: z.array(reservedOf) });

/** What came of the question to one account, on either page. */
export type AskedAccount = z.infer<typeof quotasOf>;

export const listQuotas = (signal?: AbortSignal) =>
  ask({ path: "/api/quotas", body: {}, result: quotas, signedIn: true, signal });

export const listReserved = (signal?: AbortSignal) =>
  ask({ path: "/api/reserved", body: {}, result: reserved, signedIn: true, signal });
