import { afterEach, expect, test, vi } from "vitest";
import { takeKey } from "./session";

afterEach(() => vi.unstubAllGlobals());

const at = (hash: string) => {
  const replaceState = vi.fn();
  vi.stubGlobal("location", { hash, pathname: "/servers/past", search: "?find=loom" });
  vi.stubGlobal("history", { state: null, replaceState });
  return replaceState;
};

test("takes the key and removes it from the address and the history", () => {
  const replaceState = at("#key=c40f0e");
  expect(takeKey()).toBe("c40f0e");
  expect(replaceState).toHaveBeenCalledWith(null, "", "/servers/past?find=loom");
});

test("leaves every other address alone", () => {
  for (const hash of ["", "#page", "#key=", "#monkey=1"]) {
    const replaceState = at(hash);
    expect(takeKey()).toBeNull();
    expect(replaceState).not.toHaveBeenCalled();
  }
});
