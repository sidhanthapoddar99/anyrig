// Which rows of a list a person wants to see.

/** True when every word of `find` stands in one of the texts. Large and small letters are the same. */
export function matches(find: string, texts: (string | null)[]): boolean {
  const all = texts.join("\n").toLowerCase();
  return find
    .toLowerCase()
    .split(/\s+/)
    .every((word) => all.includes(word));
}

/** What stands for "no project" in an address. No project can have this name, because it is empty. */
export const NONE = "";

/** Each value once, in the order of the alphabet, and the empty one last. */
export function choices(values: (string | null)[]): string[] {
  const once = [...new Set(values.map((value) => value ?? NONE))];
  return once.toSorted((a, b) => Number(a === NONE) - Number(b === NONE) || a.localeCompare(b));
}

/** True when nothing is chosen, or when the row has the chosen value. */
export const chosen = (choice: string | undefined, value: string | null) =>
  choice === undefined || choice === (value ?? NONE);
