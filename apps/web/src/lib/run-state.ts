// How a command on a server went, as a word.
import type { Run } from "./api";
import type { Tone } from "./server-state";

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

/** The command as a person would type it. A word with a space in it stands in quotes. */
export const commandLine = (words: string[]) =>
  words.map((word) => (/^[\w@%+=:,./~-]+$/.test(word) ? word : `'${word.replaceAll("'", `'\\''`)}'`)).join(" ");
