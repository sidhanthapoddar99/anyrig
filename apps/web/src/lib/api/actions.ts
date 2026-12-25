// What a page can bring about. Each one has a quote first, which changes nothing: what it would do, in the
// service's own words, and what the page has to send so that nothing else happens than what a person saw.
import { z } from "zod";
import type { StartForm } from "../start-fields";
import { ask } from "./client";
import { fact, job } from "./live";
import { maybe, usd } from "./snapshot";

export const startQuote = z.object({
  /** The price, the end and what is left of each cap. */
  facts: z.array(fact),
  /** Everything about it, for the question whether to start it. */
  all: z.array(fact),
  /** The most it can cost. The start is refused when it could be more by then. */
  most: usd,
  same_name: maybe(z.string()),
});
export type StartQuote = z.infer<typeof startQuote>;

export const offered = z.object({
  server_type: z.string(),
  capacity: z.enum(["on-demand", "spot"]),
  price_per_hour: usd,
  price: z.string(),
});
export type Offered = z.infer<typeof offered>;

export const extendQuote = z.object({ facts: z.array(fact), end: z.string(), most: usd });

export const endRow = z.object({
  id: z.string(),
  name: z.string(),
  server_type: z.string(),
  provider: z.string(),
  time_left: z.string(),
});
export const endQuote = z.object({
  servers: z.array(endRow),
  /** A sentence that asks for the word. */
  asks: z.string(),
  /** What has to be typed before anything ends. */
  word: z.string(),
});

/** The key makes a repeat harmless: the same work asked for again with it is the same work. */
interface Keyed {
  key: string;
}
export type Extension = z.infer<typeof extendQuote> & Keyed;
export type EndQuote = z.infer<typeof endQuote> & Keyed;

export const newKey = () => crypto.randomUUID();

/** What an empty text of a form means is the service's to say, so it gets the texts as they were typed. */
export const quoteStart = (form: StartForm, signal?: AbortSignal) =>
  ask({ path: "/api/start/quote", body: form, result: startQuote, signedIn: true, signal });

export const offers = ({ account, region }: Pick<StartForm, "account" | "region">, signal?: AbortSignal) =>
  ask({ path: "/api/start/offers", body: { account, region }, result: z.array(offered), signedIn: true, signal });

export const start = (key: string, form: StartForm, most: number) =>
  ask({ path: "/api/start", body: { key, form, most }, result: job, signedIn: true });

export const quoteExtension = async (id: string, time: string, signal?: AbortSignal): Promise<Extension> => {
  const quote = await ask({ path: "/api/extend/quote", body: { id, time }, result: extendQuote, signedIn: true, signal });
  return { ...quote, key: newKey() };
};

export const extend = (id: string, { key, end, most }: Extension) =>
  ask({ path: "/api/extend", body: { key, id, end, most }, result: job, signedIn: true });

export const quoteEnd = async (ids: string[], signal?: AbortSignal): Promise<EndQuote> => {
  const quote = await ask({ path: "/api/end/quote", body: { ids }, result: endQuote, signedIn: true, signal });
  return { ...quote, key: newKey() };
};

export const end = (key: string, ids: string[], typed: string) =>
  ask({ path: "/api/end", body: { key, ids, typed }, result: job, signedIn: true });

/** Stops a start, and ends what it has started. */
export const stopJob = (key: string) => ask({ path: "/api/jobs/stop", body: { key }, result: job, signedIn: true });

/** Takes something that is done off the list. */
export const forgetJob = (key: string) =>
  ask({ path: "/api/jobs/forget", body: { key }, result: z.unknown(), signedIn: true });
