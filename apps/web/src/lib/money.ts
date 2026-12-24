// Money as text. The service counts in millionths of a US dollar.

const MICROS = 1_000_000;

/** What something cost, in cents. A part of a cent counts as a whole one, so it never looks too cheap. */
export const money = (micros: number) => inCents(Math.ceil(micros / (MICROS / 100)));

/** What is left of a cap, in cents. It is rounded down, or it would promise money that is not there. */
export const moneyLeft = (micros: number) => inCents(Math.floor(micros / (MICROS / 100)));

function inCents(cents: number): string {
  return `$${Math.floor(cents / 100).toLocaleString("en")}.${String(cents % 100).padStart(2, "0")}`;
}

/** A price or a cap, exactly as it is, with two decimals at least: `$0.0104`, `$2.00`. */
export function price(micros: number): string {
  const [whole, part] = split(micros);
  return `$${whole.toLocaleString("en")}.${part.padEnd(2, "0")}`;
}

/** An amount as a person types it: `40`, `0.35`. */
export function plainDollars(micros: number): string {
  const [whole, part] = split(micros);
  return part ? `${whole}.${part}` : String(whole);
}

/** Reads what a person typed, as strictly as the service does, or gives nothing. */
export function readDollars(text: string): number | null {
  const found = /^(\d+)(?:\.(\d{1,6}))?$/.exec(text.trim());
  if (!found) return null;
  const micros = Number(found[1]) * MICROS + Number((found[2] ?? "").padEnd(6, "0"));
  return Number.isSafeInteger(micros) ? micros : null;
}

function split(micros: number): [whole: number, part: string] {
  const part = String(micros % MICROS).padStart(6, "0");
  return [Math.floor(micros / MICROS), part.replace(/0+$/, "")];
}
