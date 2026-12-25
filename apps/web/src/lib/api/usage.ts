// How busy the servers are, and what a run used. Every mean and every word comes from the service. A value that
// is null was not seen by anybody, and no page shows it as zero.
import { z } from "zod";
import { ask } from "./client";
import { maybe, time, usd } from "./snapshot";

const percent = maybe(z.number().nonnegative());

export const hour = z.object({
  hour: time,
  seconds_seen: z.number(),
  idle_seconds: z.number(),
  cpu_percent: percent,
  memory_percent: percent,
  gpu_percent: percent,
  /** The same in words. */
  words: z.object({ cpu: z.string(), memory: z.string(), gpu: z.string() }),
});
export type HourUse = z.infer<typeof hour>;

export const serverUse = z.object({
  server: z.string(),
  name: z.string(),
  /** One of the person's own servers. Nobody bills it, so it costs nothing while it is idle. */
  is_own: z.boolean(),
  /** In words, because an account can pay in units. */
  price: z.string(),
  open: z.boolean(),
  stands: z.object({
    is: z.enum(["busy", "idle", "waiting", "not-known"]),
    word: z.string(),
    idle_since: maybe(time),
    why: maybe(z.string()),
    /** The command that ends it, for an idle rented one. The service never does that by itself. */
    fix: maybe(z.string()),
  }),
  looked_at: maybe(time),
  silent_since: maybe(time),
  silent_why: maybe(z.string()),
  words: z.object({
    cpu: z.string(),
    memory: z.string(),
    disk: z.string(),
    gpu: z.string(),
    network: z.string(),
    looked: z.string(),
  }),
  /** Null for one that is not idle, and for an own server. */
  idle_cost_words: maybe(z.string()),
  /** Only when one server is asked for. */
  idle_in_all: maybe(z.object({ seconds: z.number(), cost_words: maybe(z.string()) })),
  /** The last 24 hours, first to last. One that nobody saw is not in it. */
  hours: z.array(hour),
  not_known: z.array(z.string()),
});
export type ServerUse = z.infer<typeof serverUse>;

export const serversUse = z.object({
  read_at: time,
  watch: z.boolean(),
  idle_minutes: z.number(),
  servers: z.array(serverUse),
  /** What the idle rented ones cost together. Null without one. */
  idle_price: maybe(z.string()),
  hint: maybe(z.string()),
});
export type ServersUse = z.infer<typeof serversUse>;

export const runReport = z.object({
  run: z.string(),
  advice: maybe(
    z.object({
      verdict: z.string(),
      text: z.string(),
      /** Such as `cpus=8,mem=32G`. */
      need: maybe(z.string()),
      offer: maybe(z.object({ server_type: z.string(), price: z.string() })),
      saving: maybe(usd),
      prices_as_of: maybe(time),
      not_known: z.array(z.string()),
    }),
  ),
  facts: z.array(z.object({ name: z.string(), value: z.string() })),
  no_prices: maybe(z.string()),
});
export type RunReport = z.infer<typeof runReport>;

/** What is kept, or with `look` what the servers say now. The service then connects to them. */
export const askServersUse = (asked: { server?: string; look: boolean }, signal?: AbortSignal) =>
  ask({ path: "/api/usage", body: asked, result: serversUse, signedIn: true, signal });

/** What a run used. With `look` the service asks the provider for the prices of today. */
export const askRunUse = (asked: { run: string; look: boolean }, signal?: AbortSignal) =>
  ask({ path: "/api/usage/run", body: asked, result: runReport, signedIn: true, signal });
