import { expect, test } from "vitest";
import { joined } from "./joined";

test("a number stays with its unit, and other words break as they like", () => {
  expect(joined("19.3 GB")).toBe("19.3\u00a0GB");
  expect(joined("30 Mar 2027, in 94 days")).toBe("30 Mar 2027, in 94\u00a0days");
  expect(joined("8 GB of 64 GB")).toBe("8\u00a0GB of 64\u00a0GB");
  expect(joined("3 Birds")).toBe("3 Birds");
});
