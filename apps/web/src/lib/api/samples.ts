// What a server did while a command ran on it.
import { z } from "zod";
import { ask } from "./client";
import { maybe, time } from "./snapshot";

/** What is in use is the most of its time, and all else the average. */
export const sample = z.object({
  /** The end of the time that it stands for. */
  at: time,
  second: z.number(),
  /** How many seconds of its time were seen. */
  seen_seconds: z.number(),
  /** Of all cores together. */
  cpu_percent: z.number(),
  memory_bytes: z.number(),
  /** Null for what the server does not count, here and in the next three. */
  disk_read_bytes_per_second: maybe(z.number()),
  disk_written_bytes_per_second: maybe(z.number()),
  received_bytes_per_second: maybe(z.number()),
  sent_bytes_per_second: maybe(z.number()),
  /** Null without a GPU, and when one of them did not answer. */
  gpu_percent: maybe(z.number()),
  gpu_memory_bytes: maybe(z.number()),
});
export type SampleView = z.infer<typeof sample>;

/** A time that nobody saw. */
export const gap = z.object({ from: time, to: time, after_second: z.number(), seconds: z.number() });

export const figures = z.object({ average: z.number(), highest: z.number() });

export const summary = z.object({
  cpu_percent: figures,
  memory_bytes: figures,
  disk_read_bytes_per_second: maybe(figures),
  disk_written_bytes_per_second: maybe(figures),
  received_bytes_per_second: maybe(figures),
  sent_bytes_per_second: maybe(figures),
  gpu_percent: maybe(figures),
  gpu_memory_bytes: maybe(figures),
});

export const sampled = z.object({
  run: z.string(),
  server: z.string(),
  server_name: maybe(z.string()),
  command: z.array(z.string()),
  started_at: time,
  ended_at: maybe(time),
  ended_by: maybe(z.enum(["limit", "stop", "restart", "not-seen"])),
  may_still_run: z.boolean(),
  /** The moment that the seconds are counted from. */
  from: time,
  step_seconds: z.number(),
  cores: maybe(z.number()),
  memory_total_bytes: z.number(),
  /** 0 when it has none, and null when nobody can tell. */
  gpus: maybe(z.number()),
  gpu_memory_total_bytes: maybe(z.number()),
  /** Of all samples, also when there are too many to send each one. Null while there is none. */
  summary: maybe(summary),
  samples: z.array(sample),
  gaps: z.array(gap),
  /** What the server does not say, in sentences. */
  not_known: z.array(z.string()),
});
export type Sampled = z.infer<typeof sampled>;

/** The samples of a run, as many as a chart can show. */
export const samplesOf = (run: string, signal?: AbortSignal) =>
  ask({ path: `/api/runs/${encodeURIComponent(run)}/samples`, result: sampled, signedIn: true, signal });
