import { expect, test } from "vitest";
import { parts } from "./line";

test("a day that nobody saw is a gap, and never a price of nothing", () => {
  expect(parts([null, 3, 4, null, null, 5])).toEqual([
    [
      { at: 1, value: 3 },
      { at: 2, value: 4 },
    ],
    [{ at: 5, value: 5 }],
  ]);
  expect(parts([null])).toEqual([]);
});
