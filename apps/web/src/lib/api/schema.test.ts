// The names in the program's own schemas against the names this page reads. A renamed or a new value then
// fails here, and not on a person's screen.
import { expect, test } from "vitest";
import endQuoteSchema from "../../../../anyrig/schemas/end-quote.json";
import extendQuoteSchema from "../../../../anyrig/schemas/extend-quote.json";
import liveSchema from "../../../../anyrig/schemas/live.json";
import offersSchema from "../../../../anyrig/schemas/offers.json";
import pagesAnswer from "../../../../anyrig/schemas/samples/pages.json";
import snapshotSchema from "../../../../anyrig/schemas/snapshot.json";
import startQuoteSchema from "../../../../anyrig/schemas/start-quote.json";
import { endQuote, endRow, extendQuote, offered, startQuote } from "./actions";
import { fact, job, live } from "./live";
import { menu } from "./menu";
import { snapshot } from "./snapshot";

const $defs = snapshotSchema.$defs as object as Record<string, { properties?: object }>;
const { shape } = snapshot;

test.each([
  ["Snapshot", shape],
  ["Computer", shape.computer.shape],
  ["ServerView", shape.servers.element.shape],
  ["RunView", shape.runs.element.shape],
  ["CopyView", shape.copies.element.shape],
  ["Spending", shape.spending.shape],
  ["Day", shape.spending.shape.days.element.shape],
  ["Share", shape.spending.shape.by_account.element.shape],
  ["Limit", shape.limits.element.shape],
  ["ProviderView", shape.providers.element.shape],
  ["AccountView", shape.accounts.element.shape],
  ["OwnServerView", shape.own_servers.element.shape],
  ["Settings", shape.settings.shape],
  ["SettingView", shape.settings.shape.fields.element.def.left.shape],
  ["Setting", shape.settings.shape.in_force.element.shape],
  ["Problem", shape.problems.element.shape],
])("reads every value of %s", (name, read) => {
  expect(Object.keys(read).toSorted()).toEqual(Object.keys($defs[name]?.properties ?? {}).toSorted());
});

test("reads the menu that the program gives", () => {
  expect(menu.safeParse(pagesAnswer.result).error).toBeUndefined();
});

const values = (schema: { $defs: object }, name: string) =>
  Object.keys((schema.$defs as Record<string, { properties?: object }>)[name]?.properties ?? {}).toSorted();
const failure = job.shape.failure.def.in.def.innerType.def.innerType;

test.each([
  ["Live", liveSchema, live.shape],
  ["Job", liveSchema, job.shape],
  ["Step", liveSchema, job.shape.steps.element.shape],
  ["Fact", liveSchema, fact.shape],
  ["Failure", liveSchema, failure.shape],
  ["Left", liveSchema, failure.shape.left.shape],
  ["Offered", offersSchema, offered.shape],
  ["EndQuote", endQuoteSchema, endQuote.shape],
  ["EndRow", endQuoteSchema, endRow.shape],
])("reads every value of %s", (name, schema, read) => {
  expect(values(schema, name)).not.toEqual([]);
  expect(Object.keys(read).toSorted()).toEqual(values(schema, name));
});

const without = (names: string[]) => names.filter((name) => name !== "plan");

test("reads of a plan only its words, because the program writes those", () => {
  expect(Object.keys(startQuote.shape).toSorted()).toEqual(without(values(startQuoteSchema, "StartQuote")));
  expect(Object.keys(extendQuote.shape).toSorted()).toEqual(without(values(extendQuoteSchema, "ExtendQuote")));
});

interface Words {
  oneOf?: { const?: string; enum?: string[] }[];
  enum?: string[];
}

function all(name: string): string[] {
  const { oneOf = [], enum: plain = [] } = (liveSchema.$defs as Record<string, Words>)[name] ?? {};
  return [...plain, ...oneOf.flatMap((one) => one.enum ?? one.const ?? [])].toSorted();
}

test("knows every state that work and its steps can have", () => {
  expect(job.shape.state.options.toSorted()).toEqual(all("State"));
  expect(job.shape.kind.options.toSorted()).toEqual(all("Kind"));
  expect(job.shape.steps.element.shape.state.options.toSorted()).toEqual(all("StepState"));
});
