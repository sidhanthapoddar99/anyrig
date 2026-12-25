import { price } from "@/lib/money";

const WIDE = 160;
const HIGH = 28;
/** Room for the width of the line at both edges. */
const EDGE = 2;

/** The parts of the line. A day that nobody saw ends one part, because nobody knows what lies between. */
export function parts(days: (number | null)[]): { at: number; value: number }[][] {
  const found: { at: number; value: number }[][] = [[]];
  days.forEach((value, at) => {
    if (value === null) found.push([]);
    else found.at(-1)?.push({ at, value });
  });
  return found.filter((part) => part.length > 0);
}

/** A price over the days in the height of a row. The lowest and the highest stand beside it in the table. */
export function Line({ days, what }: { days: (number | null)[]; what: string }) {
  const known = days.filter((value) => value !== null);
  if (known.length === 0) return <span className="text-fg-2">not known</span>;
  const [low, high] = [Math.min(...known), Math.max(...known)];
  const x = (at: number) => EDGE + (at / Math.max(1, days.length - 1)) * (WIDE - 2 * EDGE);
  // A price that never moved is a line through the middle.
  const y = (value: number) => (high === low ? HIGH / 2 : HIGH - EDGE - ((value - low) / (high - low)) * (HIGH - 2 * EDGE));
  const says = `${what}: from ${price(low)} to ${price(high)}, ${known.length} of ${days.length} days are known`;
  return (
    <svg viewBox={`0 0 ${WIDE} ${HIGH}`} className="h-7 w-40 text-chart" role="img" aria-label={says}>
      {parts(days).map((part) => {
        const [first] = part;
        if (!first) return null;
        return part.length === 1 ? (
          <circle key={first.at} cx={x(first.at)} cy={y(first.value)} r={1.5} fill="currentColor" />
        ) : (
          <polyline
            key={first.at}
            points={part.map(({ at, value }) => `${x(at)},${y(value)}`).join(" ")}
            fill="none"
            stroke="currentColor"
            strokeWidth={1.5}
            strokeLinejoin="round"
          />
        );
      })}
    </svg>
  );
}
