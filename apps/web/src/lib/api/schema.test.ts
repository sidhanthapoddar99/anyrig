// The names in the program's own schemas against the names this page reads. A renamed or a new value then
// fails here, and not on a person's screen.
import { expect, test } from "vitest";
import pagesAnswer from "../../../../anyrig/schemas/samples/pages.json";
import snapshotSchema from "../../../../anyrig/schemas/snapshot.json";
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
