import { cva } from "class-variance-authority";

const fill = cva("h-full rounded-full", {
  variants: { tone: { calm: "bg-chart", near: "bg-warn", over: "bg-bad" } },
});

interface Props {
  /** What it measures, for a screen reader. The numbers stand beside it as text. */
  label: string;
  used: number;
  most: number;
}

/** How much of a cap is used. From four fifths on it warns, and at the cap it says so. */
export function Meter({ label, used, most }: Props) {
  const share = most > 0 ? Math.min(1, used / most) : 1;
  const percent = Math.floor(share * 100);
  const tone = share >= 1 ? "over" : share >= 0.8 ? "near" : "calm";
  return (
    <div
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent}
      className="h-1.5 w-full overflow-hidden rounded-full bg-chart-track"
    >
      <div className={fill({ tone })} style={{ width: `${percent}%` }} />
    </div>
  );
}
