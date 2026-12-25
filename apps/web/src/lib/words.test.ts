// The words of the forms and of the work against the program's own, which the terminal UI draws.
import { expect, test, vi } from "vitest";
import words from "../../../anyrig/schemas/samples/words.json";
import { calmPress, isRash, TOO_SOON } from "./hooks/use-calm-yes";
import { JOB_SAYS, STEP_SAYS } from "./job-state";
import type { Limit } from "./api";
import { capPlaces, covers } from "./quote";
import { CAPACITIES, FIELDS } from "./start-fields";

test("the form has the program's fields, in its order and with its words", () => {
  const ours = Object.entries(FIELDS).map(([field, says]) => ({ field, ...says }));
  expect(ours).toEqual(words.fields.map(({ field, title, help }) => ({ field, title, help })));
  expect(CAPACITIES).toEqual(Object.fromEntries(words.capacities.map(({ is, word }) => [is, word])));
});

test("work and its steps have the program's words", () => {
  const states = Object.entries(JOB_SAYS).map(([is, { word }]) => ({ is, word }));
  expect(states).toEqual(words.states.map(({ is, word }) => ({ is, word })));
  expect(Object.keys(STEP_SAYS)).toEqual(words.steps);
  const spans = ["day", "month"] as const;
  expect(spans.map((span) => [covers(null, span), covers("work", span)])).toEqual(words.covers);
});

const limit = (account: string | null, span: Limit["span"], cap: number | null) => ({ account, span, cap }) as Limit;

test("each cap that covers the account has its place before its number is known", () => {
  const limits = [limit(null, "day", 10_000_000), limit(null, "month", null), limit("work", "day", 5_000_000), limit("team", "day", 1)];
  expect(capPlaces(limits, "work")).toEqual([
    { name: "Left after it", like: "$10.00 of $10.00, last 24 hours, all accounts" },
    { name: "", like: "$5.00 of $5.00, last 24 hours, account work" },
  ]);
});

/** Whether a press is swallowed. */
function press(key: string, repeat: boolean): boolean {
  const event = { key, repeat, target: null, preventDefault: vi.fn(), stopPropagation: vi.fn() };
  vi.stubGlobal("HTMLInputElement", EventTarget);
  calmPress(event as unknown as Parameters<typeof calmPress>[0]);
  vi.unstubAllGlobals();
  return event.preventDefault.mock.calls.length > 0;
}

test("a double click and a held key answer no question", () => {
  expect(isRash(1000, 1000 + TOO_SOON - 1)).toBe(true);
  expect(isRash(1000, 1000 + TOO_SOON)).toBe(false);
  // A question that is not open yet.
  expect(isRash(Number.POSITIVE_INFINITY, 5000)).toBe(true);
  expect([press("Enter", true), press(" ", true)]).toEqual([true, true]);
  expect([press("Enter", false), press("a", true)]).toEqual([false, false]);
});
