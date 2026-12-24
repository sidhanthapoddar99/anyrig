import { useNow } from "@/lib/stores/clock";
import { exactly, from, when } from "@/lib/time";

/** A moment, such as "today 14:05". The whole date shows when the pointer rests on it. */
export function Moment({ at, unknown = "not known" }: { at: string | null; unknown?: string }) {
  const now = useNow();
  if (!at) return unknown;
  return (
    <time dateTime={at} title={exactly(at)}>
      {when(at, now)}
    </time>
  );
}

/** How far a moment is away, such as "in 28 min" or "3 h ago". */
export function Distance({ at }: { at: string }) {
  const now = useNow();
  return (
    <time dateTime={at} title={exactly(at)}>
      {from(at, now)}
    </time>
  );
}
