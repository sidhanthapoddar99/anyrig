// Every text can be read on every ground it stands on, in both themes: WCAG AA, which is 4.5 to 1 for text
// and 3 to 1 for marks.
import { expect, test } from "vitest";
import css from "./tokens.css?raw";

const [light = "", dark = ""] = css.split('\n[data-theme="dark"] {');
const read = (text: string) => Object.fromEntries([...text.matchAll(/--([\w-]+):\s*(#[0-9a-f]{6});/g)].map((one) => [one[1], one[2]]));
const themes = { light: read(light), dark: { ...read(light), ...read(dark) } };

function brightness(hex = "") {
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((at) => {
    const part = Number.parseInt(hex.slice(at, at + 2), 16) / 255;
    return part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(one: string | undefined, other: string | undefined) {
  const [high = 0, low = 0] = [brightness(one), brightness(other)].toSorted((a, b) => b - a);
  return (high + 0.05) / (low + 0.05);
}

const GROUNDS = ["bg-1", "bg-2", "bg-3", "bg-float"];
const STATES = ["good", "warn", "bad", "info"];
const TEXTS: [text: string, grounds: string[]][] = [
  ["fg-1", [...GROUNDS, ...STATES.map((state) => `${state}-soft`)]],
  ["fg-2", [...GROUNDS, ...STATES.map((state) => `${state}-soft`)]],
  ["on-main", ["main", "main-hover"]],
  ...STATES.map((state): [string, string[]] => [state, ["bg-1", "bg-2", `${state}-soft`]]),
];

test.each(["light", "dark"] as const)("the text of the %s theme can be read", (theme) => {
  expect(Object.keys(themes[theme]).length).toBeGreaterThan(20);
  const colours = themes[theme];
  for (const [text, grounds] of TEXTS) {
    for (const ground of grounds) {
      expect(contrast(colours[text], colours[ground]), `${text} on ${ground}`).toBeGreaterThanOrEqual(4.5);
    }
  }
  for (const [mark, ground] of [["chart", "bg-1"], ["chart", "bg-2"], ["chart-lift", "bg-2"], ["info", "bg-3"]] as const) {
    expect(contrast(colours[mark], colours[ground]), `${mark} on ${ground}`).toBeGreaterThanOrEqual(3);
  }
});
