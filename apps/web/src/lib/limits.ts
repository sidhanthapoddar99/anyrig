// A cap and what is taken of it, as text. Every number comes from the service.
import type { Limit, Spending } from "./api";
import { money, moneyLeft, price } from "./money";

export const SPAN = { day: "Last 24 hours", month: "This month" } as const;

/** The row of one cap. `account` is null for all accounts together. The cap of a project file is none of these. */
export const limitOf = (limits: Limit[], account: string | null, span: Limit["span"]) =>
  limits.find((limit) => limit.project === null && limit.account === account && limit.span === span);

const orMore = (amount: string, atLeast: boolean) => (atLeast ? `at least ${amount}` : amount);

/** What was spent or set aside. "At least" when some part of it cannot be told. */
export const spent = (micros: number, atLeast: boolean) => orMore(money(micros), atLeast);

/** What the open servers cost together in an hour. One whose record cannot be read is missing from it. */
export const hourly = ({ per_hour, open_at_least }: Pick<Spending, "per_hour" | "open_at_least">) =>
  orMore(price(per_hour), open_at_least);

/** The cap itself. `known` is false while config.toml cannot be read: then nobody knows whether there is one. */
export function capText(limit: Limit, known: boolean): string {
  if (!known) return "not known";
  return limit.cap === null ? "none" : price(limit.cap);
}

/** What is spent and what is set aside, in one sentence for somebody who cannot see the bar. */
export const takenText = (limit: Limit, cap: number) =>
  `${SPAN[limit.span]}: ${spent(limit.used, limit.at_least)} spent and ${spent(limit.reserved, limit.at_least)} set aside, of a cap of ${price(cap)}`;

const FOR = { day: "in 24 hours", month: "a month" } as const;

const whose = ({ account, project }: Limit) => (project === null ? (account ?? "all accounts together") : `project ${project}`);

/** Every cap that is set, but for the one over all accounts for this time: `$25.00 in 24 hours for main`. */
export const otherCaps = (limits: Limit[], span: Limit["span"]): string[] =>
  limits.flatMap((limit) =>
    limit.cap === null || limit === limitOf(limits, null, span)
      ? []
      : `${price(limit.cap)} ${FOR[limit.span]} for ${whose(limit)}`,
  );

export interface Taken {
  /** Parts of the cap in whole percent. Together they never pass 100. */
  used: number;
  reserved: number;
  tone: "calm" | "near" | "over";
}

/**
 * How much of a cap is taken. What is set aside counts as much as what is spent, because neither is there for
 * a new server. From four fifths on it warns, and at the cap it says so.
 */
export function taken({ used, reserved }: Limit, cap: number): Taken {
  const share = (micros: number) => (cap > 0 ? Math.min(1, micros / cap) : 1);
  const both = share(used + reserved);
  const spentPart = Math.floor(share(used) * 100);
  return {
    used: spentPart,
    reserved: Math.floor(both * 100) - spentPart,
    tone: both >= 1 ? "over" : both >= 0.8 ? "near" : "calm",
  };
}

/** What a cap says in words, so the colour is never the only thing that tells it. */
export const WARNING = {
  calm: null,
  near: { tone: "warn", says: "Nearly full" },
  over: { tone: "bad", says: "No room left" },
} as const;

/** The shortest that can be said of a cap: what is left, or what is spent when that is all there is to know. */
export function shortly(limit: Limit): [amount: string, rest: string] {
  if (limit.cap === null) return [spent(limit.used, limit.at_least), "spent"];
  if (limit.left === null) return [spent(limit.used, limit.at_least), `spent of ${price(limit.cap)}`];
  return [moneyLeft(limit.left), `left of ${price(limit.cap)}`];
}

/** What a new server may still cost. */
export function leftText(limit: Limit, known: boolean): string {
  if (!known) return "not known";
  if (limit.cap === null) return "no limit";
  return limit.left === null ? "cannot be told" : moneyLeft(limit.left);
}
