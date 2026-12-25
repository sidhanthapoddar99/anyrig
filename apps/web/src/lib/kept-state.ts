// How a bucket, a snapshot or an image stands, as words. They are the program's own.
import type { Kept } from "./api";
import type { Tone } from "./server-state";
import { size } from "./size";

export const KEPT_SAYS: Record<Kept["state"], { word: string; tone: Tone }> = {
  wanted: { word: "asked for", tone: "info" },
  making: { word: "being made", tone: "info" },
  ready: { word: "ready", tone: "good" },
  ending: { word: "being deleted", tone: "warn" },
  gone: { word: "gone", tone: "plain" },
};

/** Its size. Before anybody has read it, what it counts as, because its cost comes from that. */
export function sizeOf({ bytes, counts_as, size_is_most }: Pick<Kept, "bytes" | "counts_as" | "size_is_most">): string {
  if (bytes === null) return `counts as ${size(counts_as)}`;
  return size_is_most ? `at most ${size(bytes)}` : size(bytes);
}

/** A number of days as a person types it, or null when it is none. */
export function readDays(text: string): number | null {
  const found = /^([1-9]\d{0,3})\s*d?$/.exec(text.trim());
  return found ? Number(found[1]) : null;
}
