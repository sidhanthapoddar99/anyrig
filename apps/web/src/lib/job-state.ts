// What a piece of work looks like: how far it is, and what came of it. The words are the program's own.
import type { Job, Step } from "./api";
import type { Tone } from "./server-state";

export const JOB_SAYS: Record<Job["state"], { word: string; tone: Tone }> = {
  running: { word: "at work", tone: "info" },
  stopping: { word: "stopping", tone: "warn" },
  done: { word: "done", tone: "good" },
  stopped: { word: "stopped", tone: "plain" },
  failed: { word: "failed", tone: "bad" },
};

export const STEP_SAYS: Record<Step["state"], string> = {
  "to-do": "to do",
  now: "now",
  done: "done",
  "not-done": "not done",
};

export const isAtWork = ({ state }: Job) => state === "running" || state === "stopping";

/** Whether something of it may still run and cost money. */
export const mayCost = ({ failure }: Job) => failure !== null && failure.left.may_run.length > 0;
