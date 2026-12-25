// Buckets, snapshots and images: what a page can do with them, each after a quote, and the container registries,
// which it only looks at.
import { z } from "zod";
import { ask, refusal } from "./client";
import { fact, job } from "./live";
import { type Kept, maybe, time, usd } from "./snapshot";

/** One thing to do. The names are the service's own. */
export type KeptAct =
  | {
      act: "make-bucket";
      name: string;
      account: string | null;
      region: string | null;
      use_for: "files" | "saves";
      days: number;
      most_gib: number;
    }
  | { act: "make-snapshot"; server: string; name: string; days: number }
  | { act: "keep"; what: Kept["what"]; id: string; days: number }
  | { act: "delete"; what: Kept["what"]; id: string };

/** What a person saw. The act is refused when it is no longer true. */
export const keptSeen = z.object({ per_month: usd, files: z.number(), date: maybe(time) });

export const keptQuote = z.object({
  facts: z.array(fact),
  seen: keptSeen,
  /** What has to be typed before anything is deleted. */
  word: maybe(z.string()),
});
export type KeptQuote = z.infer<typeof keptQuote>;

export const repository = z.object({
  name: z.string(),
  images: z.number(),
  bytes: maybe(z.number()),
  oldest: maybe(time),
  newest: maybe(time),
});

export const registry = z.object({
  account: z.string(),
  provider: z.string(),
  region: maybe(z.string()),
  repositories: z.array(repository),
  /** Why nobody can tell what is there. */
  problem: maybe(refusal),
  as_of: time,
});
export type Registry = z.infer<typeof registry>;

export const quoteKept = (act: KeptAct, signal?: AbortSignal) =>
  ask({ path: "/api/kept/quote", body: act, result: keptQuote, signedIn: true, signal });

export const doKept = (key: string, act: KeptAct, { seen }: KeptQuote, typed: string) =>
  ask({ path: "/api/kept", body: { key, act, seen, typed }, result: job, signedIn: true });

export const registries = (signal?: AbortSignal) =>
  ask({ path: "/api/registries", body: {}, result: z.array(registry), signedIn: true, signal });
