// What the state of a fleet, a pool or a model means for a person, as words.
import type { Fleet, Member, Model, Pool, Server, Task } from "./api";
import type { Tone } from "./server-state";
import { count } from "./utils";

interface Says {
  word: string;
  tone: Tone;
}

export const fleetSays = ({ state, lost }: Pick<Fleet, "state" | "lost">): Says => {
  if (state === "running" && lost > 0) return { word: "Running, some lost", tone: "warn" };
  return FLEET[state];
};
const FLEET: Record<Fleet["state"], Says> = {
  starting: { word: "Starting", tone: "info" },
  running: { word: "Running", tone: "good" },
  ending: { word: "Ending", tone: "warn" },
  gone: { word: "Gone", tone: "plain" },
};

export const MEMBER_SAYS: Record<Member["state"], Says> = {
  starting: { word: "Starting", tone: "info" },
  running: { word: "Running", tone: "good" },
  "past-its-end": { word: "Past its end", tone: "bad" },
  ending: { word: "Ending", tone: "warn" },
  ended: { word: "Ended", tone: "plain" },
  lost: { word: "Lost", tone: "bad" },
};

export const TASK_SAYS: Record<Task["state"], Says> = {
  waiting: { word: "Waiting", tone: "plain" },
  running: { word: "Running", tone: "info" },
  done: { word: "Done", tone: "good" },
  failed: { word: "Failed", tone: "bad" },
  lost: { word: "Lost", tone: "bad" },
  "given-up": { word: "Given up", tone: "warn" },
};

export const poolSays = ({ state, why }: Pick<Pool, "state" | "why">): Says => {
  if (state === "on" && why !== null) return { word: "On, resting", tone: "warn" };
  return POOL[state];
};
const POOL: Record<Pool["state"], Says> = {
  on: { word: "On", tone: "good" },
  "turning-off": { word: "Turning off", tone: "warn" },
  off: { word: "Off", tone: "plain" },
};

export const MODEL_SAYS: Record<Model["state"], Says> = {
  starting: { word: "Starting", tone: "info" },
  loading: { word: "Loading", tone: "info" },
  answering: { word: "Answering", tone: "good" },
  silent: { word: "Silent", tone: "bad" },
  ending: { word: "Ending", tone: "warn" },
  gone: { word: "Gone", tone: "plain" },
};

/** Such as "3 left of 100, 2 failed". */
export function workLeft({ work, tasks }: Pick<Fleet, "work" | "tasks">): string {
  if (work === "none") return "no tasks";
  const bad = [
    tasks.failed > 0 && `${tasks.failed} failed`,
    tasks.lost > 0 && `${tasks.lost} lost`,
    tasks.given_up > 0 && `${tasks.given_up} given up`,
  ];
  return [`${tasks.left} left of ${tasks.all}`, ...bad.filter(Boolean)].join(", ");
}

/** What the model answers now. A number that it did not say is never shown as none. */
export function requests({ now }: Pick<Model, "now">): string {
  if (now === null || now.running === null || now.waiting === null) return "not known";
  return `${now.running} now, ${now.waiting} waiting`;
}

/** How the servers are paid for, as words behind their type. */
export const PAID: Record<Fleet["paid"], string> = {
  "on-demand": "on demand",
  spot: "spot, so the provider may take one back at any time",
  any: "spot or on demand, whichever is cheaper",
};

export const servers = (number: number) => count(number, "server");

/** What a server was started for, such as "pool ci, waits". */
export const startedFor = ({ what, name, given_at }: NonNullable<Server["started_for"]>) =>
  `${what} ${name}${what === "pool" && given_at === null ? ", waits" : ""}`;
