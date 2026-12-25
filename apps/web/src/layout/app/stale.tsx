import type { ServiceError } from "@/lib/api";
import { Callout } from "@/components/callout";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { useNow } from "@/lib/stores/clock";
import { ago } from "@/lib/time";

/** Says that the numbers are old, since when, and why. It goes away by itself. */
export function Stale({ error }: { error: ServiceError }) {
  const { read_at } = useSnapshot();
  const now = useNow();
  return (
    <div role="status" className="px-4 pt-4 sm:px-6">
      <Callout tone="warn" title={error.message}>
        {error.fix}. These numbers are from {ago(read_at, now)}, and this page keeps trying.
      </Callout>
    </div>
  );
}
