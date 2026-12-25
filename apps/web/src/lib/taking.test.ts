import { expect, test } from "vitest";
import type { Server } from "./api";
import { endedHow, warningOf } from "./taking";

const spot = (taking: Server["taking"], more: Partial<Server> = {}) =>
  ({ capacity: "spot", open: true, taking, ...more }) as Server;

test("a provider that gives no warning is named before it takes a server back", () => {
  expect(warningOf(spot({ gives_notice: false }))).toContain("without a word");
  expect(warningOf(spot({ gives_notice: true }))).toContain("shortly before");
  // What nobody has seen yet is neither.
  expect(warningOf(spot(undefined))).toContain("Not known");
  expect(warningOf(spot({ gives_notice: true, notice: "2026-12-24T10:30:00Z" }))).toBeNull();
  expect(warningOf(spot({ gives_notice: false }, { open: false }))).toBeNull();
  expect(warningOf(spot(undefined, { capacity: "on-demand" }))).toBeNull();
});

test("a server that went early was not taken back, and nobody here ended it", () => {
  expect(endedHow(spot({ ended_how: "went-early" }))).toBe("Before its end, by nobody here");
  expect(endedHow(spot({ ended_how: "taken-back" }))).toBe("Taken back by its provider");
  expect(endedHow(spot({}))).toBeNull();
  expect(endedHow(spot(undefined))).toBeNull();
});
