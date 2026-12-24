// The first paint and the rest of the page read the same choice.
import { afterEach, expect, test, vi } from "vitest";
import firstPaint from "../../../public/theme.js?raw";
import { chooseTheme, THEME } from "./theme";

function browser(systemIsDark: boolean) {
  const kept = new Map<string, string>();
  const dataset: Record<string, string> = {};
  vi.stubGlobal("matchMedia", () => ({ matches: systemIsDark }));
  vi.stubGlobal("document", { documentElement: { dataset } });
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => kept.set(key, value),
    removeItem: (key: string) => kept.delete(key),
  });
  return { kept, dataset };
}

afterEach(() => vi.unstubAllGlobals());

test.each([
  ["system", true, "dark"],
  ["system", false, "light"],
  ["light", true, "light"],
  ["dark", false, "dark"],
] as const)("%s on a system that is dark: %s", (choice, systemIsDark, shown) => {
  const { kept, dataset } = browser(systemIsDark);
  chooseTheme(choice);
  expect(dataset.theme).toBe(shown);
  expect(kept.get(THEME)).toBe(choice === "system" ? undefined : choice);
  dataset.theme = "";
  // It is the page's own file, run as the browser runs it.
  new Function(firstPaint)();
  expect(dataset.theme).toBe(shown);
});
