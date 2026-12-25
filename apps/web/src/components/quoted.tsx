import type { Fact } from "@/lib/api";
import type { Place } from "@/lib/quote";
import { unbroken } from "@/lib/time";
import { cn } from "@/lib/utils";

interface Props {
  /** The numbers, in the service's own words. Null while they are not known. */
  facts: Fact[] | null;
  /** Where they will stand. */
  places: Place[];
  /** False for numbers of a moment ago, while new ones are on their way. */
  fresh: boolean;
}

/**
 * The numbers of a quote, each at a place that is kept free for it. An invisible text of the usual length lies
 * under each one, so the page stays as tall as it is when they come, change or go.
 */
export function Quoted({ facts, places, fresh }: Props) {
  const rows = facts ?? places.map(({ name }) => ({ name, value: "—" }));
  return (
    <dl className={cn("flex flex-col gap-2", !fresh && "text-fg-2")} aria-busy={!fresh}>
      {rows.map(({ name, value }, at) => (
        // Several caps share one name, so the place tells them apart.
        <div key={at}>
          {name && <dt className="text-xs text-fg-2">{name}</dt>}
          <dd className="grid *:col-start-1 *:row-start-1 *:wrap-anywhere">
            <span className="invisible" aria-hidden>
              {places[at]?.like}
            </span>
            <span className="tabular-nums">{unbroken(value)}</span>
          </dd>
        </div>
      ))}
    </dl>
  );
}
