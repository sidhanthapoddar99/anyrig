import { PageLink } from "@/components/page-link";
import { Meter } from "@/components/meter";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { limitOf, shortly, SPAN } from "@/lib/limits";

/** What is left for the last 24 hours, so it can be seen from every page. */
export function CapLine({ onLeave }: { onLeave?: () => void }) {
  const limit = limitOf(useSnapshot().limits, null, "day");
  if (!limit) return null;
  const [amount, rest] = shortly(limit);
  return (
    <PageLink to="/spending/limits" onClick={onLeave} className="mb-1 block rounded-md p-2 text-xs hover:bg-bg-2">
      <span className="mb-1.5 flex flex-wrap justify-between gap-x-2">
        <span className="text-fg-2">{SPAN.day}</span>
        <span>
          {amount} <span className="text-fg-2">{rest}</span>
        </span>
      </span>
      <Meter limit={limit} />
    </PageLink>
  );
}
