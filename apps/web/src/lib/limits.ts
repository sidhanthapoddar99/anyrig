// A cap and what is taken of it, as text. Every number comes from the service.
import type { Limit } from "./api";
import { money, moneyLeft, price } from "./money";

export const SPAN = { day: "Last 24 hours", month: "This month" } as const;

/** The row of one cap. `account` is null for all accounts together. */
export const limitOf = (limits: Limit[], account: string | null, span: Limit["span"]) =>
  limits.find((limit) => limit.account === account && limit.span === span);

/** What was spent. "At least" when some cost in it cannot be told. */
export const spent = (micros: number, atLeast: boolean) => (atLeast ? `at least ${money(micros)}` : money(micros));

/** The cap itself. `known` is false while config.toml cannot be read: then nobody knows whether there is one. */
export function capText(limit: Limit, known: boolean): string {
  if (!known) return "not known";
  return limit.cap === null ? "none" : price(limit.cap);
}

/** What a new server may still cost. */
export function leftText(limit: Limit, known: boolean): string {
  if (!known) return "not known";
  if (limit.cap === null) return "no limit";
  return limit.left === null ? "cannot be told" : moneyLeft(limit.left);
}
