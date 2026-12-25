import { expect, test } from "vitest";
import type { HourUse, ServerUse } from "./api";
import { saysOfUse, slots, VALUES } from "./use-state";

const hour = (at: string, cpu_percent: number | null): HourUse => ({
  hour: at,
  seconds_seen: 3600,
  idle_seconds: 0,
  cpu_percent,
  memory_percent: null,
  gpu_percent: null,
  words: { cpu: `${cpu_percent}%`, memory: "not known", gpu: "not known" },
});

test("an hour that nobody saw is a gap and never a quiet hour", () => {
  const all = slots([hour("2026-12-25T09:00:00Z", 0), hour("2026-12-25T11:00:00Z", 80)], "2026-12-25T11:20:00Z");
  expect(all).toHaveLength(24);
  expect(all.slice(-3).map((slot) => slot.use?.cpu_percent ?? null)).toEqual([0, null, 80]);
  expect(all.slice(-3).map((slot) => VALUES.map(({ says }) => says(slot))[0])).toEqual(["0%", "not known", "80%"]);
});

const stands = (its: Pick<ServerUse["stands"], "is" | "word">) =>
  saysOfUse({ stands: { ...its, why: null, fix: null, idle_since: null } } as unknown as ServerUse);

test("a badge holds a short word, and how a server waits stands beside it", () => {
  const waits = stands({ is: "waiting", word: "◌ waits in pool quick for 1h 02m" });
  expect(waits).toEqual({ word: "waits", more: "in pool quick for 1h 02m", tone: "info" });
  expect(stands({ is: "idle", word: "▲ idle 47m" })).toEqual({ word: "idle 47m", more: null, tone: "warn" });
});
