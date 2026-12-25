import { type KeyboardEvent, useRef, useState } from "react";
import { useNow } from "@/lib/stores/clock";
import { when } from "@/lib/time";
import { cn } from "@/lib/utils";
import type { Slot, Value } from "@/lib/use-state";

const MARKS = [0, 50, 100];

/** Every how many hours one gets its name, counted back from now. */
const NAMED = 6;

interface Props {
  value: Value;
  slots: Slot[];
}

/**
 * One value over the last hours, from 0 to 100 percent. The axis is the same for every value, so two of these
 * under each other can be compared. An hour that nobody saw stays empty and has a line of dashes at its foot,
 * because an empty place alone looks like a quiet hour.
 */
export function Hours({ value: { title, of, says }, slots }: Props) {
  const now = useNow();
  const [shown, setShown] = useState<number | null>(null);
  const [stop, setStop] = useState(slots.length - 1);
  const bars = useRef<(HTMLDivElement | null)[]>([]);
  const move = (event: KeyboardEvent) => {
    const steps: Record<string, number> = { ArrowLeft: stop - 1, ArrowRight: stop + 1, Home: 0, End: slots.length - 1 };
    const next = steps[event.key];
    if (next === undefined || !slots[next]) return;
    event.preventDefault();
    setStop(next);
    bars.current[next]?.focus();
  };
  const at = shown === null ? undefined : slots[shown];

  return (
    <figure className="min-w-0 text-xs text-fg-2">
      <figcaption className="mb-2 flex justify-between gap-4">
        <span className="text-sm text-fg-1">{title}</span>
        {/* The hour under the pointer. It stands beside the title, where it hides no bar. */}
        <span className="tabular-nums" aria-hidden>
          {at && `${when(at.at, now)}: ${says(at)}`}
        </span>
      </figcaption>
      <div className="flex gap-2">
        <div className="relative h-20 w-9 shrink-0" aria-hidden>
          {MARKS.map((mark) => (
            <span key={mark} className="absolute right-0 translate-y-1/2 tabular-nums" style={{ bottom: `${mark}%` }}>
              {mark}%
            </span>
          ))}
        </div>
        <div className="min-w-0 flex-1">
          <div className="relative h-20">
            {MARKS.map((mark) => (
              <div key={mark} className="absolute inset-x-0 h-px bg-chart-grid" style={{ bottom: `${mark}%` }} />
            ))}
            <div
              role="group"
              aria-label={`${title} of each hour. The arrow keys go from hour to hour.`}
              className="absolute inset-0 flex"
              onKeyDown={move}
              onPointerLeave={() => setShown(null)}
            >
              {slots.map((slot, place) => {
                const its = of(slot);
                return (
                  <div
                    key={slot.at}
                    ref={(bar) => void (bars.current[place] = bar)}
                    role="img"
                    aria-label={`${when(slot.at, now)}: ${says(slot)}`}
                    tabIndex={place === stop ? 0 : -1}
                    className="flex h-full min-w-0 flex-1 items-end justify-center px-px"
                    onPointerEnter={() => setShown(place)}
                    onFocus={() => {
                      setStop(place);
                      setShown(place);
                    }}
                    onBlur={() => setShown(null)}
                  >
                    {its === null ? (
                      <div className="w-full max-w-6 border-b border-dashed border-border-2" />
                    ) : (
                      <div
                        className={cn("min-h-0.5 w-full max-w-6 rounded-t-sm", place === shown ? "bg-chart-lift" : "bg-chart")}
                        style={{ height: `${Math.min(100, its)}%` }}
                      />
                    )}
                  </div>
                );
              })}
            </div>
          </div>
          <Names slots={slots} now={now} />
        </div>
      </div>
    </figure>
  );
}

/** Some of the hours by name, below their bars. */
const Names = ({ slots, now }: { slots: Slot[]; now: ReturnType<typeof useNow> }) => (
  <div className="mt-2 flex" aria-hidden>
    {slots.map((slot, place) => (
      <span key={slot.at} className="flex h-4 min-w-0 flex-1 justify-center">
        {(slots.length - 1 - place) % NAMED === 0 && place > 0 && (
          <span className="whitespace-nowrap">{when(slot.at, now).split("\u00a0").at(-1)}</span>
        )}
      </span>
    ))}
  </div>
);
