// How a background job stands, as a sign's colour. The words are the program's own.
import type { BackgroundJob } from "./api";
import type { Tone } from "./server-state";

/** What nobody has heard of lately is never shown as sure. */
export function jobTone({ exit_code, is_old, state }: BackgroundJob): Tone {
  if (is_old) return "warn";
  if (state === "ended") return exit_code === 0 ? "good" : exit_code === null ? "warn" : "bad";
  if (state === "starting" || state === "running" || state === "waiting") return "info";
  return state === "stopped" ? "plain" : "warn";
}

export const isOver = ({ state }: BackgroundJob) => !["starting", "running", "waiting"].includes(state);

/** What a person types to stop it. */
export const endOfId = (id: string) => id.slice(-4);
