// What a person typed into a setting, before it is sent.
import type { Field } from "@/lib/api";
import { plainDollars, readDollars } from "@/lib/money";

/** The value as it stands in the box. */
export function textOf(field: Field): string {
  if (typeof field.value !== "number") return "";
  return field.is === "dollars" ? plainDollars(field.value) : String(field.value);
}

export type Entry =
  /** `send` is what the service takes. `amount` is the same in the unit of `field.value`; null is no limit. */
  { ok: true; send: unknown; amount: number | null } | { ok: false; why: string };

/** Reads the box. The service checks again: this only says at once what it would refuse. */
export function readEntry(field: Field, text: string): Entry {
  const typed = text.trim();
  if (field.is === "dollars") {
    if (typed === "") return { ok: true, send: null, amount: null };
    const amount = readDollars(typed);
    if (amount === null) return { ok: false, why: "Give an amount of US dollars, such as 20 or 0.35" };
    return { ok: true, send: typed, amount };
  }
  const least = field.is === "minutes" ? field.least : 1;
  const most = field.is === "hours" || field.is === "minutes" ? field.most : Number.MAX_SAFE_INTEGER;
  const time = /^\d+$/.test(typed) ? Number(typed) : -1;
  const unit = field.is === "minutes" ? "minutes" : "hours";
  if (time < least || time > most) return { ok: false, why: `Give a whole number of ${unit} from ${least} to ${most}` };
  return { ok: true, send: time, amount: time };
}

/** Whether a change lets anyrig spend more, or run longer, than now. Then the page asks first. */
export function loosens(field: Field, next: unknown): boolean {
  if (!field.key.startsWith("caps.")) return false;
  const now = typeof field.value === "number" ? field.value : null;
  if (now === null) return false;
  return typeof next === "number" ? next > now : true;
}
