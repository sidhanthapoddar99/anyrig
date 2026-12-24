import { expect, test } from "vitest";
import { choices, chosen, matches, NONE } from "./filter";

test("finds by every word, wherever it stands", () => {
  expect(matches("", ["loom-bench"])).toBe(true);
  expect(matches("BENCH c7a", ["loom-bench", "c7a.8xlarge"])).toBe(true);
  expect(matches("bench atlas", ["loom-bench", null])).toBe(false);
});

test("offers each value once, and no project last", () => {
  expect(choices(["loom", null, "atlas", "loom"])).toEqual(["atlas", "loom", NONE]);
});

test("no choice lets everything through, and no project is a choice of its own", () => {
  expect(chosen(undefined, "loom")).toBe(true);
  expect(chosen("loom", null)).toBe(false);
  expect(chosen(NONE, null)).toBe(true);
  expect(chosen(NONE, "loom")).toBe(false);
});
