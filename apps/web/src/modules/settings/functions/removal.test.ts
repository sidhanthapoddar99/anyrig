import { expect, test } from "vitest";
import type { Limit } from "@/lib/api";
import { removalText } from "./removal";

const limit = (account: string | null, span: Limit["span"], dollars: number | null) =>
  ({ account, project: null, span, cap: dollars === null ? null : dollars * 1_000_000 }) as Limit;

test("says what a cap covers and which other caps still apply", () => {
  const limits = [limit(null, "day", 40), limit(null, "month", 400), limit("main", "day", 25), limit("main", "month", null)];
  const day = removalText("caps.day", limits);
  expect(day).toContain("covers what all accounts together spend in any 24 hours. It is $40.00 now.");
  expect(day).toContain("Other caps still apply: $400.00 a month for all accounts together, $25.00 in 24 hours for main.");
  expect(removalText("caps.month", limits)).toContain("Other caps still apply: $40.00 in 24 hours for all accounts together, $25.00");
});

test("does not promise another cap when there is none", () => {
  const text = removalText("caps.day", [limit(null, "day", 40), limit(null, "month", null), limit("main", "day", null)]);
  expect(text).toContain("No other cap is set.");
  expect(text).not.toContain("still apply");
});

test("has nothing to say about a setting that is no cap on money", () => {
  expect(removalText("caps.hours", [])).toBeNull();
});
