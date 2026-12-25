import { expect, test } from "vitest";
import type { Fleet, Numbers } from "./api";
import { fleetSays, poolSays, requests, workLeft } from "./fleets-state";

const numbers: Numbers = {
  at: "2026-12-25T10:00:00Z",
  running: 0,
  waiting: 0,
  cache: null,
  prompt_tokens: null,
  generation_tokens: null,
};

test("a number that a model did not say is never shown as none", () => {
  expect(requests({ now: numbers })).toBe("0 now, 0 waiting");
  expect(requests({ now: { ...numbers, running: null } })).toBe("not known");
  expect(requests({ now: { ...numbers, waiting: null } })).toBe("not known");
  expect(requests({ now: null })).toBe("not known");
});

test("a fleet says what went wrong with its work and its servers", () => {
  const tasks: Fleet["tasks"] = { all: 100, left: 3, done: 93, failed: 2, lost: 1, given_up: 1, not_here: 0 };
  expect(workLeft({ work: "tasks", tasks })).toBe("3 left of 100, 2 failed, 1 lost, 1 given up");
  expect(workLeft({ work: "none", tasks })).toBe("no tasks");
  expect(fleetSays({ state: "running", lost: 1 }).tone).toBe("warn");
  expect(fleetSays({ state: "gone", lost: 1 }).word).toBe("Gone");
});

test("a pool that is on and starts nothing does not look well", () => {
  expect(poolSays({ state: "on", why: null }).tone).toBe("good");
  expect(poolSays({ state: "on", why: "It has spent its $10.00" }).tone).toBe("warn");
});
