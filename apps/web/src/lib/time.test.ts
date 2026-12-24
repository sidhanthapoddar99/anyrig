import { expect, test } from "vitest";
import { size } from "./size";
import * as time from "./time";

/** As a person reads it. The spaces inside never break, which the last test holds. */
const read =
  <T extends unknown[]>(write: (...args: T) => string) =>
  (...args: T) =>
    write(...args).replaceAll("\u00a0", " ");
const [ago, between, dayName, from, length, when] = [
  read(time.ago),
  read(time.between),
  read(time.dayName),
  read(time.from),
  read(time.length),
  read(time.when),
];

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
// In the time zone of the computer that tests, because that is how the page reads it.
const now = new Date(2026, 11, 25, 14, 5).getTime();
const at = (offset: number) => new Date(now + offset).toISOString();

test("writes a length in its two largest units", () => {
  expect(length(-5)).toBe("0 s");
  expect(length(45_900)).toBe("45 s");
  expect(length(28 * MINUTE)).toBe("28 min");
  expect(length(2 * HOUR)).toBe("2 h");
  expect(length(2 * HOUR + 24 * MINUTE)).toBe("2 h 24 min");
  expect(length(25 * HOUR)).toBe("1 day 1 h");
  expect(length(72 * HOUR)).toBe("3 days");
  expect(between(at(0), at(90 * MINUTE))).toBe("1 h 30 min");
});

test("says how far a moment is away", () => {
  expect(from(at(28 * MINUTE), now)).toBe("in 28 min");
  expect(from(at(-HOUR), now)).toBe("1 h ago");
  expect(ago(at(-2000), now)).toBe("just now");
});

test("names the day beside the time", () => {
  expect(when(at(0), now)).toBe("today 14:05");
  expect(when(at(12 * HOUR), now)).toBe("tomorrow 02:05");
  expect(when(at(-15 * HOUR), now)).toBe("yesterday 23:05");
  expect(when(new Date(2026, 10, 27, 9, 0).toISOString(), now)).toBe("27 Nov 09:00");
  expect(when(new Date(2025, 10, 27, 9, 0).toISOString(), now)).toBe("27 Nov 2025 09:00");
});

test("a day stays the same day in every time zone", () => {
  expect(dayName("2026-12-01")).toBe("1 Dec");
});

test("a time, a date and a size never break over two lines", () => {
  const whole = [time.length(45_000), time.length(28 * MINUTE), time.length(26 * HOUR), time.when(at(0), now), time.dayName("2026-12-01"), size(48_200_000)];
  expect(whole.filter((text) => text.includes(" "))).toEqual([]);
});
