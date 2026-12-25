// The words of the forms and of the work against the program's own, which the terminal UI draws.
import { expect, test, vi } from "vitest";
import words from "../../../anyrig/schemas/samples/words.json";
import { calmPress, isRash, TOO_SOON } from "./hooks/use-calm-yes";
import { JOB_SAYS, STEP_SAYS } from "./job-state";
import type { Limit } from "./api";
import { ACCOUNT_SAYS, isNeed, NEED, WHOSE_SAYS } from "./looks";
import { sampled } from "./api/samples";
import { figuresOf, MEASURES, rhythm, secondsOf, topOf, unseen } from "./measure";
import { OWN_SAYS } from "./own-state";
import { projectText } from "./project";
import { capPlaces, covers } from "./quote";
import { CAPACITIES, FIELDS, HOWS } from "./start-fields";

test("the form has the program's fields, in its order and with its words", () => {
  const ours = Object.entries(FIELDS).map(([field, says]) => ({ field, ...says }));
  expect(ours).toEqual(words.fields.map(({ field, title, help }) => ({ field, title, help })));
  expect(CAPACITIES).toEqual(Object.fromEntries(words.capacities.map(({ is, word }) => [is, word])));
  expect(HOWS).toEqual(Object.fromEntries(words.hows.map(({ is, word }) => [is, word])));
});

test("work and its steps have the program's words", () => {
  const states = Object.entries(JOB_SAYS).map(([is, { word }]) => ({ is, word }));
  expect(states).toEqual(words.states.map(({ is, word }) => ({ is, word })));
  expect(Object.keys(STEP_SAYS)).toEqual(words.steps);
  const spans = ["day", "month"] as const;
  const whom = [
    { account: null, project: null },
    { account: "work", project: null },
    { account: null, project: "loom" },
  ];
  expect(spans.map((span) => whom.map((one) => covers({ ...one, span })))).toEqual(words.covers);
});

test("accounts, owners and the project file have the program's words", () => {
  expect(Object.entries(ACCOUNT_SAYS).map(([is, { word }]) => ({ is, word }))).toEqual(words.accounts);
  expect(Object.entries(WHOSE_SAYS).map(([is, { word, means }]) => ({ is, means, word }))).toEqual(words.whose);
  expect(projectText({ ...words.project.file, image: null, labels: {} })).toBe(words.project.says);
  expect(Object.entries(OWN_SAYS).map(([is, { word }]) => ({ is, word }))).toEqual(words.own_servers);
  expect(NEED).toBe(words.need);
  expect([isNeed(NEED), isNeed("t3.small")]).toEqual([true, false]);
});

/** Here a space that never breaks stands before a unit. */
const plain = (text: string | null) => text?.replaceAll("\u00a0", " ") ?? null;

test("samples and their charts have the program's words and tops", () => {
  const { charts, run, ...around } = words.samples;
  const all = sampled.parse(run);
  const ours = MEASURES.map((one) => ({
    is: one.is,
    title: one.title,
    limit: plain(one.limit(all)),
    most: one.most(all),
    top: plain(one.text(topOf(one, all))),
    figures: figuresOf(one, all)?.map(plain),
  }));
  expect(ours).toEqual(charts);
  expect({ length: secondsOf(all), rhythm: plain(rhythm(all)), unseen: plain(unseen(all)) }).toEqual(around);
});

const limit = (account: string | null, span: Limit["span"], cap: number | null, project: string | null = null) =>
  ({ account, project, span, cap }) as Limit;

test("each cap that covers the account has its place before its number is known", () => {
  const limits = [limit(null, "day", 10_000_000), limit(null, "month", null), limit("work", "day", 5_000_000), limit("team", "day", 1)];
  const usual = [
    { name: "Left after it", like: "$10.00 of $10.00, last 24 hours, all accounts" },
    { name: "", like: "$5.00 of $5.00, last 24 hours, account work" },
  ];
  expect(capPlaces(limits, "work", null)).toEqual(usual);
  // The cap of a project counts for its own servers alone, whichever account pays.
  const both = [...limits, limit(null, "day", 2_000_000, "loom")];
  expect(capPlaces(both, "work", "other")).toEqual(usual);
  expect(capPlaces(both, "work", "loom")).toEqual([...usual, { name: "", like: "$2.00 of $2.00, last 24 hours, project loom" }]);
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
