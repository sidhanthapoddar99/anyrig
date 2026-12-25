// How a command on a server went, as a word.
import type { Run, Snapshot } from "./api";
import type { Tone } from "./server-state";
import { between } from "./time";

export interface RunSays {
  /** The same word for the same outcome, for the filter. */
  is: "Running" | "Done" | "Failed" | "Not known";
  tone: Tone;
  /** What is known beyond that word. */
  more: string | null;
}

const BY: Record<NonNullable<Run["ended_by"]>, string> = {
  limit: "Its limit ended it",
  stop: "Somebody stopped it",
  restart: "The server started again",
  "not-seen": "It is over, and nobody saw how it ended",
};

/**
 * `serverOpen` says whether its server may still be there. A command cannot outlive its server. The person's own
 * servers are never gone.
 */
export function runSays({ ended_at, exit_code, ended_by, may_still_run, provider }: Run, serverOpen: boolean): RunSays {
  if (may_still_run) return { is: "Not known", tone: "warn", more: "Nobody follows it any more, and it may still run" };
  if (ended_by) return { is: exit_code === null ? "Not known" : "Failed", tone: "warn", more: BY[ended_by] };
  if (exit_code === 0) return { is: "Done", tone: "good", more: null };
  if (exit_code !== null) return { is: "Failed", tone: "bad", more: `Exit code ${exit_code}` };
  if (!ended_at && (serverOpen || provider === "own")) return { is: "Running", tone: "info", more: null };
  return { is: "Not known", tone: "plain", more: ended_at ? "It ended, and its exit code is not known" : "Its server is gone" };
}

/**
 * How a command ended in time. When nobody saw it, the time of its record is only when somebody found that out, so
 * nothing is said of it.
 */
export function endOf({ started_at, ended_at, ended_by, may_still_run }: Run) {
  const unseen = may_still_run || ended_by === "restart" || ended_by === "not-seen";
  if (!ended_at || unseen) return null;
  return { at: ended_at, took: between(started_at, ended_at) };
}

/** Whether samples of it still come. */
export const goesOn = (run: Run, serverOpen: boolean) => runSays(run, serverOpen).is === "Running";

/** The servers that may still be there: the open ones, and the person's own, which nothing here ends. */
export const thereNow = ({ servers, own_servers }: Snapshot) =>
  new Set([...servers.flatMap((one) => (one.open ? [one.id] : [])), ...own_servers.flatMap((one) => one.id ?? [])]);

/** The command as a person would type it. A word with a space in it stands in quotes. */
export const commandLine = (words: string[]) =>
  words.map((word) => (/^[\w@%+=:,./~-]+$/.test(word) ? word : `'${word.replaceAll("'", `'\\''`)}'`)).join(" ");
