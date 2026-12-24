import { cva } from "class-variance-authority";
import type { Limit } from "@/lib/api";
import { taken, takenText, WARNING } from "@/lib/limits";
import { Badge } from "./badge";

const track = cva("flex h-1.5 w-full gap-0.5 overflow-hidden rounded-full", {
  variants: { tone: { calm: "bg-chart-track", near: "bg-warn-soft", over: "bg-bad-soft" } },
});
const fill = cva("rounded-full", {
  variants: { part: { used: "", reserved: "" }, tone: { calm: "", near: "", over: "" } },
  compoundVariants: [
    { part: "used", tone: "calm", className: "bg-chart" },
    { part: "used", tone: "near", className: "bg-warn" },
    { part: "used", tone: "over", className: "bg-bad" },
    { part: "reserved", tone: "calm", className: "bg-chart/50" },
    { part: "reserved", tone: "near", className: "bg-warn/50" },
    { part: "reserved", tone: "over", className: "bg-bad/50" },
  ],
});

/**
 * How much of a cap is taken: what is spent, and paler after it what is set aside. A word says when there is
 * little room or none. Nothing without a cap.
 */
export function Meter({ limit }: { limit: Limit }) {
  if (limit.cap === null) return null;
  const { used, reserved, tone } = taken(limit, limit.cap);
  const warning = WARNING[tone];
  return (
    <>
      <div
        role="meter"
        aria-label={takenText(limit, limit.cap)}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={used + reserved}
        className={track({ tone })}
      >
        {used > 0 && <div className={fill({ part: "used", tone })} style={{ width: `${used}%` }} />}
        {reserved > 0 && <div className={fill({ part: "reserved", tone })} style={{ width: `${reserved}%` }} />}
      </div>
      {warning && (
        <div className="mt-1.5">
          <Badge tone={warning.tone}>{warning.says}</Badge>
        </div>
      )}
    </>
  );
}

/** The colour of one part of the bar, to stand before its amount. */
export function MeterKey({ limit, part }: { limit: Limit; part: "used" | "reserved" }) {
  if (limit.cap === null) return null;
  const { tone } = taken(limit, limit.cap);
  return <span className={fill({ part, tone, className: "mr-1.5 inline-block size-2" })} aria-hidden />;
}
