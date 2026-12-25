import { expect, test } from "vitest";
import { ground, joined, line, share } from "./shape";

const span = (from: number, to: number, value: number) => ({ from, to, value });

test("a line has a step for each number and never runs over a gap", () => {
  const before = [span(0, 1, 50), span(1, 2, 100)];
  const after = [span(7, 8, 25)];
  expect(joined([...before, ...after])).toEqual([before, after]);
  expect(line(before, 100)).toBe("M0 50H1L1 0H2");
  // A number that stands alone is still a line.
  expect(line(after, 50)).toBe("M7 50H8");
  expect(ground(before, 100)).toBe("M0 50H1L1 0H2V100H0Z");
  expect([joined([]), ground([], 1)]).toEqual([[], ""]);
});

test("no number stands above the chart, and none can break it", () => {
  expect([share(5, 10), share(30, 10), share(3, 0)]).toEqual([50, 100, 0]);
});
