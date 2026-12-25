// What the service tells a page that is open: everything there is, once at the beginning and again after each
// change, by whichever anyrig on this computer. It is one long answer and no EventSource, because that one
// cannot send the token in a header.
import { queryOptions, skipToken } from "@tanstack/react-query";
import { z } from "zod";
import { check, noAnswer, refusal, send } from "./client";
import { maybe, snapshot, time } from "./snapshot";

const step = z.object({ says: z.string(), state: z.enum(["to-do", "now", "done", "not-done"]) });

export const fact = z.object({ name: z.string(), value: z.string() });

/** Work that a page asked for, such as a start, in the service's own words. */
export const job = z.object({
  key: z.string(),
  kind: z.enum(["start", "extend", "end", "keep", "delete"]),
  state: z.enum(["running", "stopping", "done", "stopped", "failed"]),
  title: z.string(),
  servers: z.array(z.string()),
  began_at: time,
  finished_at: maybe(time),
  steps: z.array(step),
  notes: z.array(z.string()),
  says: maybe(z.string()),
  facts: z.array(fact),
  failure: maybe(
    z.object({
      refusal,
      field: maybe(z.string()),
      /** Whether something may still run and cost money, and which servers. */
      left: z.object({ may_run: z.array(z.string()), says: z.string() }),
    }),
  ),
});

export const live = z.object({ version: z.string(), snapshot, jobs: z.array(job) });

export type Live = z.infer<typeof live>;
export type Job = z.infer<typeof job>;
export type Step = z.infer<typeof step>;
export type Fact = z.infer<typeof fact>;

/** What pages asked for, newest first. It comes with the numbers. */
export const jobsQuery = queryOptions<Job[]>({ queryKey: ["jobs"], queryFn: skipToken, enabled: false });

/** The service says something every five seconds at least. After this long without a word it is not there. */
export const SILENCE = 12_000;

/**
 * Hands over each line that the service sends. It ends when the service ends its answer, and throws when
 * there is none, when it is refused, and when the service has been silent for too long.
 */
export async function listen(signal: AbortSignal, onLine: (now: Live) => void): Promise<void> {
  const silence = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const heard = () => {
    clearTimeout(timer);
    timer = setTimeout(() => silence.abort(), SILENCE);
  };
  heard();
  try {
    const both = AbortSignal.any([signal, silence.signal]);
    const answer = await send({ path: "/api/live", signedIn: true, signal: both });
    if (!answer.ok || !answer.body) {
      check(await answer.json().catch(() => undefined), live);
      throw noAnswer();
    }
    const reader = answer.body.pipeThrough(new TextDecoderStream()).getReader();
    let rest = "";
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return;
      heard();
      const lines = (rest + value).split("\n");
      rest = lines.pop() ?? "";
      for (const line of lines) onLine(check(parse(line), live));
    }
  } catch (error) {
    if (signal.aborted) throw error;
    // The browser's own words for a lost connection are no help to anybody.
    if (silence.signal.aborted || error instanceof TypeError) throw noAnswer();
    throw error;
  } finally {
    clearTimeout(timer);
    // A line that could not be read leaves the answer open.
    silence.abort();
  }
}

function parse(line: string): unknown {
  try {
    return JSON.parse(line);
  } catch {
    return undefined;
  }
}
