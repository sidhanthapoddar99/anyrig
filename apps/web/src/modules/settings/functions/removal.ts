// What a person should know before a cap goes.
import type { Limit } from "@/lib/api";
import { otherCaps } from "@/lib/limits";
import { price } from "@/lib/money";

const COVERS = { day: "in any 24 hours", month: "in a month" } as const;

/** What the cap covers, and which caps stay. Nothing for a setting that is no cap on money. */
export function removalText(key: string, limits: Limit[]): string | null {
  const span = key === "caps.day" ? "day" : key === "caps.month" ? "month" : null;
  if (!span) return null;
  const cap = limits.find((limit) => limit.account === null && limit.span === span)?.cap ?? null;
  const now = cap === null ? "" : ` It is ${price(cap)} now.`;
  const others = otherCaps(limits, span);
  const rest = others.length > 0 ? `Other caps still apply: ${others.join(", ")}.` : "No other cap is set.";
  return `This cap covers what all accounts together spend ${COVERS[span]}.${now} Without it, anyrig may spend more than it may now. ${rest}`;
}
