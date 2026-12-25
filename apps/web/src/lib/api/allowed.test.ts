// The names in the program's own schemas against the names these two pages read.
import { expect, test } from "vitest";
import { quota, quotas, reserved, reservedOne } from "./allowed";

type Defs = Record<string, { properties?: object }>;

const files = import.meta.glob<{ $defs: Defs }>("../../../../anyrig/schemas/{quotas,reserved}.json", {
  import: "default",
  eager: true,
});

const values = (file: string, name: string) => {
  const [, schema] = Object.entries(files).find(([path]) => path.endsWith(`/${file}.json`)) ?? [];
  return Object.keys(schema?.$defs[name]?.properties ?? {}).toSorted();
};

test.each([
  ["quotas", "Limits", quotas.shape],
  ["quotas", "Limit", quota.shape],
  ["quotas", "AskedLimits", quotas.shape.asked.element.shape],
  ["reserved", "Listing", reserved.shape],
  ["reserved", "Reserved", reservedOne.shape],
  ["reserved", "Asked", reserved.shape.asked.element.shape],
])("reads every value of %s, %s", (file, name, read) => {
  expect(values(file, name)).not.toEqual([]);
  expect(Object.keys(read).toSorted()).toEqual(values(file, name));
});
