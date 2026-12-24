// The page's theme: what the person chose in this browser, or else what the system has. The choice of the
// terminal UI is another one, in config.toml, because a dark terminal beside a light browser is common.
// public/theme.js does the first paint with the same key.
import { useSyncExternalStore } from "react";

export const THEME = "anyrig.theme";
export const THEMES = ["system", "light", "dark"] as const;
export type Theme = (typeof THEMES)[number];

const listeners = new Set<() => void>();
const system = () => matchMedia("(prefers-color-scheme: dark)");

/** For a browser that keeps nothing: the choice then lasts as long as the page is open. */
let unkept: Theme = "system";

function choice(): Theme {
  try {
    const kept = localStorage.getItem(THEME);
    return kept === "light" || kept === "dark" ? kept : unkept;
  } catch {
    return unkept;
  }
}

function apply() {
  const theme = choice();
  const dark = theme === "dark" || (theme === "system" && system().matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  for (const listener of listeners) listener();
}

export function chooseTheme(theme: Theme) {
  try {
    if (theme === "system") localStorage.removeItem(THEME);
    else localStorage.setItem(THEME, theme);
    unkept = "system";
  } catch {
    unkept = theme;
  }
  apply();
}

/** Follows the system and the other tabs. Called once, when the page starts. */
export function watchTheme() {
  system().addEventListener("change", apply);
  addEventListener("storage", (event) => {
    if (event.key === THEME || event.key === null) apply();
  });
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export const useTheme = () => useSyncExternalStore(subscribe, choice, () => "system" as const);
