import { PageLink } from "@/components/page-link";
import { Meter } from "@/components/meter";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { limitOf, SPAN, spent } from "@/lib/limits";
import { price } from "@/lib/money";

/** The last 24 hours against the cap for a day, so it can be seen from every page. */
export function CapLine({ onLeave }: { onLeave?: () => void }) {
  const limit = limitOf(useSnapshot().limits, null, "day");
  if (!limit) return null;
  return (
    <PageLink to="/spending/limits" onClick={onLeave} className="mb-1 block rounded-md p-2 text-xs hover:bg-bg-2">
      <span className="flex justify-between gap-2">
        <span className="text-fg-2">{SPAN.day}</span>
        <span>
          {spent(limit.used, limit.at_least)}
          {limit.cap !== null && <span className="text-fg-2"> of {price(limit.cap)}</span>}
        </span>
      </span>
      {limit.cap !== null && (
        <span className="mt-1.5 block">
          <Meter label="Used of the cap for a day" used={limit.used} most={limit.cap} />
        </span>
      )}
    </PageLink>
  );
}
