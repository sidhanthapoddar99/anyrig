import { cva } from "class-variance-authority";
import type { Limit } from "@/lib/api";
import { taken, takenText } from "@/lib/limits";

const track = cva("flex h-1.5 w-full gap-0.5 overflow-hidden rounded-full", {
  variants: { tone: { calm: "bg-chart-track", near: "bg-warn-soft", over: "bg-bad-soft" } },
});
const spentPart = cva("h-full rounded-full", {
  variants: { tone: { calm: "bg-chart", near: "bg-warn", over: "bg-bad" } },
});
const reservedPart = cva("h-full rounded-full", {
  variants: { tone: { calm: "bg-chart/50", near: "bg-warn/50", over: "bg-bad/50" } },
});

/** How much of a cap is taken: what is spent, and paler after it what is set aside. Nothing without a cap. */
export function Meter({ limit }: { limit: Limit }) {
  if (limit.cap === null) return null;
  const { used, reserved, tone } = taken(limit, limit.cap);
  return (
    <div
      role="meter"
      aria-label={takenText(limit, limit.cap)}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={used + reserved}
      className={track({ tone })}
    >
      {used > 0 && <div className={spentPart({ tone })} style={{ width: `${used}%` }} />}
      {reserved > 0 && <div className={reservedPart({ tone })} style={{ width: `${reserved}%` }} />}
    </div>
  );
}
