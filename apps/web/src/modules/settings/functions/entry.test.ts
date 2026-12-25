import { expect, test } from "vitest";
import type { Field } from "@/lib/api";
import { loosens, readEntry, textOf } from "./entry";

const dollars = (value: number | null) => ({ key: "caps.day", is: "dollars", value }) as Field;
const hours = (key: string, value: number) => ({ key, is: "hours", most: 24, value }) as Field;

test("reads what a person typed, in the shape the service takes", () => {
  expect(readEntry(dollars(null), " 0.35 ")).toEqual({ ok: true, send: "0.35", amount: 350_000 });
  expect(readEntry(dollars(null), "")).toEqual({ ok: true, send: null, amount: null });
  expect(readEntry(hours("caps.hours", 24), "4")).toEqual({ ok: true, send: 4, amount: 4 });
  for (const wrong of ["abc", "-1", "1,5"]) expect(readEntry(dollars(null), wrong).ok, wrong).toBe(false);
  for (const wrong of ["", "0", "25", "1.5"]) expect(readEntry(hours("caps.hours", 24), wrong).ok, wrong).toBe(false);
});

test("shows a value as it was typed", () => {
  expect(textOf(dollars(30_500_000))).toBe("30.5");
  expect(textOf(dollars(null))).toBe("");
});

test("asks before a cap is raised or removed, and for nothing else", () => {
  expect(loosens(dollars(20_000_000), 20_000_001)).toBe(true);
  expect(loosens(dollars(20_000_000), null)).toBe(true);
  expect(loosens(dollars(20_000_000), 10_000_000)).toBe(false);
  expect(loosens(dollars(null), 10_000_000)).toBe(false);
  expect(loosens(hours("caps.hours", 8), 24)).toBe(true);
  expect(loosens(hours("defaults.hours", 4), 24)).toBe(false);
});

test("holds minutes to the least and the most that the service takes", () => {
  const minutes = { key: "usage.idle_minutes", is: "minutes", least: 15, most: 1440, value: 60 } as Field;
  expect(readEntry(minutes, "90")).toEqual({ ok: true, send: 90, amount: 90 });
  for (const wrong of ["", "14", "1441", "1.5"]) expect(readEntry(minutes, wrong).ok, wrong).toBe(false);
});
