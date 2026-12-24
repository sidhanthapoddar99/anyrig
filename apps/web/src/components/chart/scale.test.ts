import { expect, test } from "vitest";
import { marks } from "./scale";

test("the marks are round and reach over the largest value", () => {
  expect(marks(0)).toEqual([0]);
  expect(marks(9_870_000)).toEqual([0, 5_000_000, 10_000_000]);
  expect(marks(12_000)).toEqual([0, 5_000, 10_000, 15_000]);
  for (const largest of [1, 37, 999_999, 1_000_001, 73_000_000]) {
    const all = marks(largest);
    expect(all.at(-1)).toBeGreaterThanOrEqual(largest);
    expect(all.length).toBeLessThanOrEqual(5);
  }
});
