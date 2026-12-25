// What a sample tells about a server, in the program's own words and as numbers that can be drawn.
import type { Sampled, SampleView } from "./api";
import { size } from "./size";
import { length } from "./time";
import { count } from "./utils";

type Value = Exclude<keyof SampleView, "at" | "second" | "seen_seconds">;

interface Measure {
  is: string;
  title: string;
  value: Value;
  text: (number: number) => string;
  /** The most that there can be. Null for what has no such limit. */
  most: (all: Sampled) => number | null;
  /** What the most is, in words. */
  limit: (all: Sampled) => string;
}

function percent(number: number): string {
  return `${number > 0 && number < 9.95 ? number.toFixed(1) : number.toFixed(0)}\u00a0%`;
}
const bytes = (number: number) => size(Math.floor(number));
const rate = (number: number) => `${bytes(number)}/s`;

const of = (text: string | null) => (text === null ? "" : `of ${text}`);
const some = (number: number | null, one: string) => of(number === null ? null : count(number, one));
const amount = (number: number | null) => of(number === null ? null : bytes(number));
const moves = (is: string, title: string, value: Value): Measure => ({
  is,
  title,
  value,
  text: rate,
  most: () => null,
  limit: () => "",
});

/** In the order in which every screen shows them. */
export const MEASURES: Measure[] = [
  { is: "cpu", title: "CPU", value: "cpu_percent", text: percent, most: () => 100, limit: ({ cores }) => some(cores, "core") },
  {
    is: "memory",
    title: "Memory",
    value: "memory_bytes",
    text: bytes,
    most: ({ memory_total_bytes }) => memory_total_bytes,
    limit: ({ memory_total_bytes }) => amount(memory_total_bytes),
  },
  moves("disk-read", "Read from disk", "disk_read_bytes_per_second"),
  moves("disk-written", "Written to disk", "disk_written_bytes_per_second"),
  moves("received", "Received", "received_bytes_per_second"),
  moves("sent", "Sent", "sent_bytes_per_second"),
  { is: "gpu", title: "GPU", value: "gpu_percent", text: percent, most: () => 100, limit: ({ gpus }) => some(gpus, "GPU") },
  {
    is: "gpu-memory",
    title: "GPU memory",
    value: "gpu_memory_bytes",
    text: bytes,
    most: ({ gpu_memory_total_bytes }) => gpu_memory_total_bytes,
    limit: ({ gpu_memory_total_bytes }) => amount(gpu_memory_total_bytes),
  },
];

/** The average and the highest of all samples, in words. Null when none has it, such as a GPU that is not there. */
export function figuresOf({ value, text }: Measure, { summary }: Sampled): [average: string, highest: string] | null {
  const its = summary?.[value];
  return its ? [text(its.average), text(its.highest)] : null;
}

/** Where its chart ends at the top: the most that there can be, or the next round number above the highest. */
export function topOf({ value, most }: Measure, all: Sampled): number {
  return most(all) ?? round(Math.max(0, ...all.samples.map((one) => one[value] ?? 0)));
}

/** 1, 2 or 5 with zeros behind it, and not less than a kilobyte. */
function round(highest: number): number {
  for (let unit = 1000; ; unit *= 10) {
    const top = [1, 2, 5].map((step) => step * unit).find((number) => number >= highest);
    if (top !== undefined) return top;
  }
}

/** How many seconds a chart shows, from the first one to the last that was seen or missed. */
export function secondsOf({ samples, gaps }: Sampled): number {
  const missed = gaps.at(-1);
  return Math.max(samples.at(-1)?.second ?? 0, missed ? missed.after_second + missed.seconds : 0);
}

/** How the samples lie in time. */
export function rhythm({ samples, step_seconds: step }: Sampled): string {
  return `${count(samples.length, "sample")}, ${step === 1 ? "one a second" : `one for ${length(step * 1000)}`}`;
}

/** The times that nobody saw. Null without one. */
export function unseen({ gaps }: Sampled): string | null {
  const seconds = gaps.reduce((all, one) => all + one.seconds, 0);
  return seconds > 0 ? `${length(seconds * 1000)}, in ${count(gaps.length, "gap")}` : null;
}
