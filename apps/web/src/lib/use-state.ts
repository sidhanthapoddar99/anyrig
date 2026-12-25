// What a server does, as a word with a tone. The words are the service's own.
import type { HourUse, ServerUse } from "./api";
import type { Tone } from "./server-state";

const TONES: Record<ServerUse["stands"]["is"], Tone> = { busy: "good", idle: "warn", waiting: "info", "not-known": "plain" };

/** The service's word begins with its own sign. A badge has one already. How a server waits is too long for a badge,
 * because a pool can have a long name. */
export function saysOfUse({ stands }: ServerUse): { word: string; more: string | null; tone: Tone } {
  const said = stands.word.replace(/^[^\p{L}\p{N}]+/u, "");
  const tone = TONES[stands.is];
  if (stands.is !== "waiting") return { word: said, more: stands.why ?? null, tone };
  const [word = said, ...more] = said.split(" ");
  return { word, more: more.join(" ") || null, tone };
}

export interface Slot {
  /** When the hour begins. */
  at: string;
  /** Null when nobody saw anything of it. */
  use: HourUse | null;
}

const HOUR = 3_600_000;
const HOURS = 24;

/** The last 24 hours, one by one. The ones that nobody saw are there too, so that a gap can be seen. */
export function slots(hours: HourUse[], readAt: string): Slot[] {
  const last = Math.floor(Date.parse(readAt) / HOUR);
  const seen = new Map(hours.map((hour) => [Math.floor(Date.parse(hour.hour) / HOUR), hour]));
  return Array.from({ length: HOURS }, (_, place) => {
    const hour = last - (HOURS - 1) + place;
    return { at: new Date(hour * HOUR).toISOString(), use: seen.get(hour) ?? null };
  });
}

export interface Value {
  title: string;
  /** In percent. Null for an hour that nobody saw. */
  of: (slot: Slot) => number | null;
  /** The same as the service says it, and never a zero for what nobody saw. */
  says: (slot: Slot) => string;
}

const value = (title: string, percent: "cpu_percent" | "memory_percent" | "gpu_percent", words: keyof HourUse["words"]): Value => ({
  title,
  of: ({ use }) => use?.[percent] ?? null,
  says: ({ use }) => use?.words[words] ?? "not known",
});

/** What an hour shows, in the order of every face. */
export const VALUES: Value[] = [
  value("CPU", "cpu_percent", "cpu"),
  value("Memory", "memory_percent", "memory"),
  value("GPU", "gpu_percent", "gpu"),
];
