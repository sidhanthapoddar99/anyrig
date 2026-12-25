import { expect, test } from "vitest";
import type { Copy, Limit, Run, Server, Snapshot } from "./api";
import { ServiceError } from "./api";
import { copySays } from "./copy-state";
import { capText, leftText, shortly, spent, taken, takenText } from "./limits";
import { commandLine, endOf, goesOn, runSays, thereNow } from "./run-state";
import { serverSays } from "./server-state";
import { serviceState } from "./service-state";

const now = Date.parse("2026-12-25T12:00:00Z");
const later = "2026-12-25T13:00:00Z";
const before = "2026-12-25T11:00:00Z";
const server = (state: Server["state"], proved_end: string | null, reserved_end = later) =>
  serverSays({ state, proved_end, reserved_end } as Server, now);

test("each state of a server has its word, and what is not normal says what it means", () => {
  expect(server("proved", later)).toEqual({ label: "Running", tone: "good", means: null });
  expect(server("gone", before)).toEqual({ label: "Gone", tone: "plain", means: null });
  expect(server("wanted", null)).toMatchObject({ label: "Asked for", means: expect.stringContaining("may already bill") });
  expect(server("pending", null)).toMatchObject({ label: "End not proved", means: expect.stringContaining("not proved") });
  expect(server("ending", before)).toMatchObject({ label: "Ending", means: expect.stringContaining("may still cost money") });
});

test("a server that nobody saw end says so, and that its cost is the most it can be", () => {
  const unseen = (gone_at: string) =>
    serverSays({ state: "gone", proved_end: before, reserved_end: before, is_end_unknown: true, gone_at } as Server, now);
  expect(unseen(before)).toMatchObject({ label: "Ended, time not known", means: expect.stringContaining("the most") });
  const early = unseen("2026-12-25T10:59:59Z");
  expect(early).toMatchObject({ label: "Gone before its end", means: expect.stringContaining("Nobody here ended it") });
});

test("a server past its end never looks as if it simply runs", () => {
  const says = { label: "Past its end", tone: "bad", means: expect.stringContaining("1h\u00a000m ago") };
  expect(server("proved", before)).toMatchObject(says);
  expect(server("pending", null, before)).toMatchObject(says);
});

test("a server that stands still before its end does not look as if it runs", () => {
  const still = (proved_end: string) =>
    serverSays({ state: "proved", proved_end, reserved_end: proved_end, not_running_since: before } as Server, now);
  expect(still(later)).toMatchObject({ label: "Not running", tone: "bad", means: expect.stringContaining("may cost money") });
  expect(still(before)).toMatchObject({ label: "Past its end" });
});

const run = (ended_at: string | null, exit_code: number | null, open: boolean) =>
  runSays({ ended_at, exit_code } as Run, open).is;

test("a command says how it went, and never guesses", () => {
  expect(run(null, null, true)).toBe("Running");
  expect(run(null, null, false)).toBe("Not known");
  expect(run(before, null, true)).toBe("Not known");
  expect(run(before, 0, false)).toBe("Done");
  expect(run(before, 101, false)).toBe("Failed");
});

test("a command whose end nobody saw has no time of an end, and brings no more samples", () => {
  const own = { started_at: before, ended_at: null, exit_code: null, ended_by: null, provider: "own" } as Run;
  expect([goesOn(own, false), endOf(own)]).toEqual([true, null]);
  const lost = { ...own, may_still_run: true };
  expect([goesOn(lost, true), endOf(lost), runSays(lost, true).is]).toEqual([false, null, "Not known"]);
  for (const ended_by of ["restart", "not-seen"] as const) {
    const found = { ...own, ended_at: later, ended_by };
    expect([goesOn(found, true), endOf(found), runSays(found, true).is]).toEqual([false, null, "Not known"]);
  }
  for (const ended_by of ["limit", "stop", null] as const)
    expect(endOf({ ...own, ended_at: later, ended_by })).toEqual({ at: later, took: expect.stringContaining("2h") });
});

test("the servers that may be there are the open ones and every own one that is confirmed", () => {
  const servers = [{ id: "a", open: true }, { id: "b", open: false }];
  const own_servers = [{ id: "c" }, { id: null }];
  expect(thereNow({ servers, own_servers } as Snapshot)).toEqual(new Set(["a", "c"]));
});

const copy = (ended_at: string | null, outcome: Copy["outcome"], open: boolean) =>
  copySays({ ended_at, outcome } as Copy, open).is;

test("a copy says whether it is whole, and never guesses", () => {
  expect(copy(null, null, true)).toBe("Going on");
  expect(copy(null, null, false)).toBe("Not known");
  expect(copy(before, "whole", false)).toBe("Whole");
  expect(copy(before, "broken-off", true)).toBe("Broke off");
  expect(copy(before, "not-known", true)).toBe("Not known");
  // One from before copies had an outcome.
  expect(copy(before, null, true)).toBe("Not known");
});

test("writes a command so that it can be run again", () => {
  expect(commandLine(["cargo", "bench", "--workspace"])).toBe("cargo bench --workspace");
  expect(commandLine(["sh", "-c", "echo 'a b'", ""])).toBe(`sh -c 'echo '\\''a b'\\''' ''`);
});

test("what is left of a cap is told only when it is known", () => {
  const limit = { cap: 40_000_000, left: 14_999_999 } as Limit;
  expect(leftText(limit, true)).toBe("$14.99");
  expect(leftText({ ...limit, left: null }, true)).toBe("cannot be told");
  expect(leftText({ ...limit, cap: null, left: null }, true)).toBe("no limit");
  // An unreadable file must not look like one without a cap.
  expect(leftText({ ...limit, cap: null, left: null }, false)).toBe("not known");
  expect(capText({ ...limit, cap: null }, false)).toBe("not known");
  expect(capText({ ...limit, cap: null }, true)).toBe("none");
  expect(spent(1_000_000, true)).toBe("at least $1.00");
});

test("what is set aside takes as much of a cap as what is spent", () => {
  const cap = 40_000_000;
  const limit = { span: "day", used: 10_750_000, reserved: 14_240_000, at_least: false } as Limit;
  expect(taken(limit, cap)).toEqual({ used: 26, reserved: 36, tone: "calm" });
  expect(takenText(limit, cap)).toBe("Last 24 hours: $10.75 spent and $14.24 set aside, of a cap of $40.00");
  // Neither alone comes near the cap, and both together do.
  expect(taken({ ...limit, reserved: 21_250_000 }, cap)).toMatchObject({ tone: "near" });
  expect(taken({ ...limit, reserved: 29_250_000 }, cap)).toEqual({ used: 26, reserved: 74, tone: "over" });
  expect(taken({ ...limit, used: 50_000_000 }, cap)).toEqual({ used: 100, reserved: 0, tone: "over" });
  expect(taken({ ...limit, used: 0, reserved: 0 }, 0)).toMatchObject({ tone: "over" });
});

test("the short line of a cap says what is left, and never a left that is not known", () => {
  const limit = { used: 10_750_000, cap: 40_000_000, left: 15_010_000, at_least: false } as Limit;
  expect(shortly(limit)).toEqual(["$15.01", "left of $40.00"]);
  expect(shortly({ ...limit, left: null, at_least: true })).toEqual(["at least $10.75", "spent of $40.00"]);
  expect(shortly({ ...limit, cap: null, left: null })).toEqual(["$10.75", "spent"]);
});

const failed = (cause: string) => new ServiceError(cause, "", "");

const state = (hasNumbers: boolean, cause?: string, signingIn = false, link?: string) =>
  serviceState({
    hasNumbers,
    error: cause ? failed(cause) : null,
    signingIn,
    signInError: link ? failed(link) : null,
  });

test("the page knows where it stands with the service", () => {
  expect(state(false)).toEqual({ is: "loading" });
  expect(state(true)).toEqual({ is: "here", error: null });
  expect(state(false, "signed-out", true)).toEqual({ is: "loading" });
  expect(state(true, "signed-out")).toEqual({ is: "signed-out", why: null });
  expect(state(false, "signed-out", false, "not-allowed")).toMatchObject({ is: "signed-out", why: { cause: "not-allowed" } });
  expect(state(true, undefined, false, "not-allowed")).toEqual({ is: "here", error: null });
  expect(state(true, "no-answer")).toMatchObject({ is: "here", error: { cause: "no-answer" } });
  expect(state(false, "no-answer")).toMatchObject({ is: "stopped" });
  for (const cause of ["newer-schema", "older-schema"]) expect(state(true, cause)).toMatchObject({ is: "stopped" });
});
