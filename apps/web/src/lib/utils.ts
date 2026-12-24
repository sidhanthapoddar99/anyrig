import { type ClassValue, clsx } from "clsx";
import { extendTailwindMerge } from "tailwind-merge";

// tailwind-merge has to know the names globals.css adds, or it takes text-title for a colour and drops it.
const merge = extendTailwindMerge({
  extend: { classGroups: { "font-size": [{ text: ["title", "heading", "number"] }], rounded: [{ rounded: ["card"] }] } },
});

/** Joins class names. The last one wins where two say something about the same thing. */
export const cn = (...classes: ClassValue[]) => merge(clsx(classes));

/** `1 server`, `3 servers`. */
export const count = (number: number, one: string, many = `${one}s`) =>
  `${number.toLocaleString("en")} ${number === 1 ? one : many}`;
