import { expect, test } from "vitest";
import { money, moneyLeft, plainDollars, price, readDollars } from "./money";

test("a cost is in cents and never looks lower than it is", () => {
  expect(money(0)).toBe("$0.00");
  expect(money(1)).toBe("$0.01");
  expect(money(2_000_000)).toBe("$2.00");
  expect(money(1_234_567_891)).toBe("$1,234.57");
  expect(money(990_001)).toBe("$1.00");
});

test("what is left never looks higher than it is", () => {
  expect(moneyLeft(9_999)).toBe("$0.00");
  expect(moneyLeft(1_999_999)).toBe("$1.99");
});

test("a price keeps every decimal", () => {
  expect(price(10_400)).toBe("$0.0104");
  expect(price(1_642_240)).toBe("$1.64224");
  expect(price(1_500_000)).toBe("$1.50");
});

test("reads what the service reads, and writes it back", () => {
  for (const text of ["40", "0.35", "1.234567", "0"]) expect(plainDollars(readDollars(text) ?? -1)).toBe(text);
  expect(readDollars(" 7.50 ")).toBe(7_500_000);
  for (const wrong of ["", ".", "1.", ".5", "-1", "+1", "1e3", "1.2345678", "1,5", "$5", "99999999999999999999"]) {
    expect(readDollars(wrong), wrong).toBeNull();
  }
});
