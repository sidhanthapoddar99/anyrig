import type { KeyboardEvent, PointerEvent } from "react";
import { length } from "@/lib/time";
import { ground, joined, line, share, type Span } from "./shape";

interface Drawn {
  spans: Span[];
  /** The times that nobody saw. */
  gaps: { from: number; to: number }[];
  /** Where the chart ends at the top. */
  top: number;
  /** How many seconds it shows. */
  long: number;
  /** The second that somebody points at, in this chart or in another one over the same time. */
  at: number | null;
}

interface Props extends Drawn {
  title: string;
  /** What the most is, such as "of 8 cores". */
  limit: string;
  /** What is said while nobody points at a time. */
  figures: string;
  text: (value: number) => string;
  onAt: (at: number | null) => void;
}

const seconds = (number: number) => length(number * 1000);
const within = (second: number, long: number) => Math.min(long, Math.max(1, second));
const spanAt = (spans: Span[], at: number) => spans.find(({ from, to }) => from < at && at <= to);

/** The second that a key leads to. Nothing for a key that means nothing here. */
function secondOf(key: string, now: number, long: number): number | undefined {
  const far = Math.max(1, Math.round(long / 10));
  const steps: Record<string, number> = {
    ArrowLeft: now - 1,
    ArrowRight: now + 1,
    PageDown: now - far,
    PageUp: now + far,
    Home: 1,
    End: long,
  };
  return steps[key];
}

/**
 * Numbers over time. The pointer or the arrow keys show one moment, and it stands in the place of the figures, so
 * that nothing moves and nothing is covered. A time that nobody saw is hatched, and no line runs over it.
 */
export function OverTime({ title, limit, figures, text, onAt, ...drawn }: Props) {
  const { spans, top, long, at } = drawn;
  const here = at === null ? undefined : spanAt(spans, at);
  const said = here ? text(here.value) : "nobody saw it";

  const point = (event: PointerEvent<HTMLDivElement>) => {
    const { left, width } = event.currentTarget.getBoundingClientRect();
    onAt(within(Math.ceil(((event.clientX - left) / width) * long), long));
  };
  const move = (event: KeyboardEvent) => {
    const next = secondOf(event.key, at ?? long, long);
    if (next === undefined) return;
    event.preventDefault();
    onAt(within(next, long));
  };

  return (
    <figure className="min-w-0 rounded-card border border-border-1 p-4">
      <figcaption>
        <span className="flex flex-wrap justify-between gap-x-3">
          <span className="text-heading">{title}</span>
          <span className="text-fg-2">{limit}</span>
        </span>
        <span className="mt-0.5 block text-fg-2">
          {at !== null && <span className="text-fg-1">{said}</span>}
          {at === null ? figures : ` at ${seconds(at)}`}
        </span>
      </figcaption>
      <div className="mt-4 flex gap-2 text-xs text-fg-2">
        <div className="flex h-28 min-w-14 shrink-0 flex-col justify-between text-right" aria-hidden>
          <span className="-translate-y-1/2">{text(top)}</span>
          <span className="translate-y-1/2">{text(0)}</span>
        </div>
        <div className="min-w-0 flex-1">
          <div
            role="slider"
            tabIndex={0}
            aria-label={`${title}, ${figures}. The arrow keys go through the time.`}
            aria-valuemin={1}
            aria-valuemax={long}
            aria-valuenow={at ?? long}
            aria-valuetext={at === null ? figures : `${said} at ${seconds(at)}`}
            className="relative h-28 touch-pan-y"
            onPointerMove={point}
            onPointerDown={point}
            onPointerLeave={() => onAt(null)}
            onFocus={() => onAt(at ?? long)}
            onBlur={() => onAt(null)}
            onKeyDown={move}
          >
            <Plot {...drawn} />
          </div>
          <div className="mt-1.5 flex justify-between" aria-hidden>
            <span>0s</span>
            <span>{seconds(long)}</span>
          </div>
        </div>
      </div>
    </figure>
  );
}

function Plot({ spans, gaps, top, long, at }: Drawn) {
  const part = (second: number) => `${(second / long) * 100}%`;
  const here = at === null ? undefined : spanAt(spans, at);
  const middle = here ? (here.from + here.to) / 2 : (at ?? 0) - 0.5;
  return (
    <div className="pointer-events-none">
      {["bottom-0", "bottom-1/2", "bottom-full"].map((place) => (
        <div key={place} className={`absolute inset-x-0 h-px bg-chart-grid ${place}`} />
      ))}
      <svg viewBox={`0 0 ${long} 100`} preserveAspectRatio="none" className="absolute inset-0 size-full overflow-visible" aria-hidden>
        {joined(spans).map((group) => (
          <g key={group[0]?.from}>
            <path d={ground(group, top)} className="fill-chart/15" />
            <path d={line(group, top)} className="fill-none stroke-chart stroke-2" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
          </g>
        ))}
      </svg>
      {gaps.map(({ from, to }) => (
        <div key={from} className="absolute inset-y-0 min-w-1 bg-bg-1 bg-unseen" style={{ left: part(from), width: part(to - from) }} />
      ))}
      {at !== null && <div className="absolute inset-y-0 w-px bg-fg-3" style={{ left: part(middle) }} />}
      {here && (
        <div
          className="absolute size-2.5 -translate-x-1/2 translate-y-1/2 rounded-full border-2 border-bg-1 bg-chart"
          style={{ left: part(middle), bottom: `${share(here.value, top)}%` }}
        />
      )}
    </div>
  );
}
