// What a server does, as a word with a tone. The words are the service's own.
import type { HourUse, ServerUse } from "./api";
import type { Tone } from "./server-state";

const TONES: Record<ServerUse["stands"]["is"], Tone> = { busy: "good", idle: "warn", "not-known": "plain" };

/** The service's word begins with its own sign. A badge has one already. */
export const saysOfUse = ({ stands }: ServerUse): { word: string; tone: Tone } => ({
  word: stands.word.replace(/^[^\p{L}\p{N}]+/u, ""),
  tone: TONES[stands.is],
});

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

/** `37%`, and never a zero for what nobody saw. */
export const share = (percent: number | null) => (percent === null ? "not known" : `${Math.round(percent)}%`);
