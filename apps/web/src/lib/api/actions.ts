// What a page can bring about. Each one has a quote first, which changes nothing: what it would do, in the
// service's own words, and what the page has to send so that nothing else happens than what a person saw.
import { z } from "zod";
import type { StartForm } from "../start-fields";
import { chosen } from "./catalog";
import { ask } from "./client";
import { fact, job } from "./live";
import { maybe, project as projectFile, usd } from "./snapshot";

const text = z.string();

/** A form with the place in it that was chosen for it. */
export const filled = z.object({
  account: text,
  server_type: text,
  region: text,
  capacity: maybe(z.enum(["on-demand", "spot", "any"])),
  count: text,
  at_least: text,
  time: text,
  traffic_out: text,
  name: text,
  description: text,
  project: text,
  labels: text,
  max_usd: text,
  /** The image or snapshot that it starts from, by its ID. The quote puts the project's own here. */
  image: maybe(text),
});

export const startQuote = z.object({
  /** Where it should run and why, when the form left that to anyrig. */
  chosen: maybe(chosen),
  /** The form with that place in it. The start sends this one, so that nothing is chosen again. */
  form: maybe(filled),
  /** The price, the end and what is left of each cap. */
  facts: z.array(fact),
  /** The question whether to start it. */
  asks: z.string(),
  /** Everything about it, for that question. */
  all: z.array(fact),
  /** The most it can cost. The start is refused when it could be more by then. */
  most: usd,
  /** What to know besides, such as that there is no room for all. */
  note: maybe(z.string()),
  /** The project file that was in force. The start is refused when it is another one by then. */
  project: maybe(projectFile),
});
export type StartQuote = z.infer<typeof startQuote>;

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

export const start = (key: string, typed: StartForm, { most, project, form }: Pick<StartQuote, "most" | "project" | "form">) =>
  ask({ path: "/api/start", body: { key, form: form ?? typed, most, project }, result: job, signedIn: true });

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
