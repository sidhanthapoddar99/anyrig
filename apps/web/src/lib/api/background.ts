// The background jobs: commands that go on without this computer. Asking the servers may bring output here, and
// lets follow what was agreed to when a job was started.
import { z } from "zod";
import { ask, refusal } from "./client";
import { endedHow, maybe, time, usd } from "./snapshot";

const line = z.object({
  id: z.string(),
  name: z.string(),
  project: maybe(z.string()),
  state: z.enum(["starting", "running", "waiting", "ended", "stopped", "lost", "out-of-money", "out-of-time", "no-server"]),
  /** The same in words, with the reason. */
  state_words: z.string(),
  server: maybe(z.string()),
  server_name: maybe(z.string()),
  servers: z.number(),
  started_at: maybe(time),
  ended_at: maybe(time),
  seconds: maybe(z.number()),
  /** Null when nobody saw how it ended, and that is never 0. */
  exit_code: maybe(z.number()),
  last_line: z.string(),
  is_whole: z.boolean(),
  seen_at: maybe(time),
  /** Whether nobody has heard of it lately. */
  is_old: z.boolean(),
  is_open: z.boolean(),
  /** Whether this computer may stop it. */
  is_ours: z.boolean(),
  problem: maybe(refusal),
});
export type BackgroundJob = z.infer<typeof line>;

export const jobList = z.object({ asked_at: time, jobs: z.array(line), damaged: z.array(refusal) });
export type JobList = z.infer<typeof jobList>;

const stream = z.object({ here: z.number(), there: z.number() });

export const jobShown = z.object({
  line,
  job: z.object({
    command: z.array(z.string()),
    runs_in: maybe(z.string()),
    out: stream,
    err: stream,
    no_room: maybe(z.string()),
    pulls: z.array(
      z.object({
        from: z.string(),
        to: z.string(),
        came: z.enum(["not-yet", "whole", "not-there", "never"]),
        why: maybe(z.string()).optional(),
      }),
    ),
    ends_server: z.boolean(),
    saves_until: maybe(time),
    problem: maybe(refusal),
  }),
  saves: z.array(
    z.object({ number: z.number(), place: z.string(), made_at: time, bytes: z.number(), state: z.string() }),
  ),
  lost: z.array(z.object({ id: z.string(), name: maybe(z.string()), ended_how: maybe(endedHow) })),
  /** Of all its servers together. */
  cost_so_far: maybe(usd),
  server_ends_at: maybe(time),
});
export type JobShown = z.infer<typeof jobShown>;

export const tail = z.object({ text: z.string(), bytes: z.number(), is_cut: z.boolean() });
export type Tail = z.infer<typeof tail>;

/** Every job, the newest first. With `asks` the servers are asked before. */
export const backgroundJobs = (asks: boolean, signal?: AbortSignal) =>
  ask({ path: "/api/background", body: { all: true, asks }, result: jobList, signedIn: true, signal });

export const backgroundJob = (id: string, signal?: AbortSignal) =>
  ask({ path: "/api/background/show", body: { id }, result: jobShown, signedIn: true, signal });

/** The end of what it printed, as far as it is on this computer. */
export const backgroundOutput = (id: string, errors: boolean, signal?: AbortSignal) =>
  ask({ path: "/api/background/output", body: { id, errors }, result: tail, signedIn: true, signal });

/** `typed` is the end of the ID, as the person typed it. */
export const stopBackgroundJob = (id: string, typed: string) =>
  ask({ path: "/api/background/stop", body: { id, typed }, result: jobShown, signedIn: true });
