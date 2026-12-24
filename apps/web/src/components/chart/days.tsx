import { type KeyboardEvent, useRef, useState } from "react";
import type { Spending } from "@/lib/api";
import { money, price } from "@/lib/money";
import { dayName } from "@/lib/time";
import { cn } from "@/lib/utils";
import { marks } from "./scale";

/** Every how many days one gets its name, counted back from today. */
const NAMED = 7;

/**
 * The cost of each day as bars. The pointer or the arrow keys show one day at a time. The whole column of a
 * day takes the pointer, because the bar of a cheap day is too small to hit.
 */
export function Days({ days }: { days: Spending["days"] }) {
  const [shown, setShown] = useState<number | null>(null);
  const [stop, setStop] = useState(days.length - 1);
  const bars = useRef<(HTMLDivElement | null)[]>([]);
  const axis = marks(Math.max(0, ...days.map((day) => day.cost)));
  const top = axis.at(-1) || 1;

  const move = (event: KeyboardEvent) => {
    const steps: Record<string, number> = { ArrowLeft: stop - 1, ArrowRight: stop + 1, Home: 0, End: days.length - 1 };
    const next = steps[event.key];
    if (next === undefined || !days[next]) return;
    event.preventDefault();
    setStop(next);
    bars.current[next]?.focus();
  };

  return (
    <div className="flex gap-2 text-xs text-fg-2">
      <div className="relative h-44 min-w-12 shrink-0" aria-hidden>
        {/* The widest amount makes the room for all of them. */}
        <span className="invisible tabular-nums">{price(top)}</span>
        {axis.map((mark) => (
          <span key={mark} className="absolute right-0 translate-y-1/2 tabular-nums" style={{ bottom: `${(mark / top) * 100}%` }}>
            {price(mark)}
          </span>
        ))}
      </div>
      <div className="min-w-0 flex-1">
        <div className="relative h-44">
          {axis.map((mark) => (
            <div key={mark} className="absolute inset-x-0 h-px bg-chart-grid" style={{ bottom: `${(mark / top) * 100}%` }} />
          ))}
          <div
            role="group"
            aria-label="Cost of each day. The arrow keys go from day to day."
            className="absolute inset-0 flex"
            onKeyDown={move}
            onPointerLeave={() => setShown(null)}
          >
            {days.map((day, place) => (
              <div
                key={day.date}
                ref={(bar) => void (bars.current[place] = bar)}
                role="img"
                aria-label={`${dayName(day.date)}: ${money(day.cost)}`}
                tabIndex={place === stop ? 0 : -1}
                className="flex h-full min-w-0 flex-1 items-end justify-center px-px"
                onPointerEnter={() => setShown(place)}
                onFocus={() => {
                  setStop(place);
                  setShown(place);
                }}
                onBlur={() => setShown(null)}
              >
                <div
                  className={cn("w-full max-w-6 rounded-t-sm", place === shown ? "bg-chart-lift" : "bg-chart", day.cost > 0 && "min-h-0.5")}
                  style={{ height: `${(day.cost / top) * 100}%` }}
                />
              </div>
            ))}
          </div>
          {shown !== null && <Tip days={days} place={shown} />}
        </div>
        <div className="mt-2 flex" aria-hidden>
          {days.map((day, place) => (
            <span key={day.date} className="flex h-4 min-w-0 flex-1 justify-center">
              {(days.length - 1 - place) % NAMED === 0 && <span className="whitespace-nowrap">{dayName(day.date)}</span>}
            </span>
          ))}
        </div>
      </div>
    </div>
  );
}

/** The day under the pointer. It stands on the side where there is room. */
function Tip({ days, place }: { days: Spending["days"]; place: number }) {
  const day = days[place];
  if (!day) return null;
  const middle = ((place + 0.5) / days.length) * 100;
  const side = middle > 50 ? { right: `${100 - middle}%` } : { left: `${middle}%` };
  return (
    <div
      className="pointer-events-none absolute top-0 z-10 mx-4 rounded-md border border-border-2 bg-bg-float px-3 py-2 whitespace-nowrap"
      style={side}
      aria-hidden
    >
      <p className="text-sm text-fg-1">{money(day.cost)}</p>
      <p>{dayName(day.date)}</p>
    </div>
  );
}
