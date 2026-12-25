import { Callout } from "@/components/callout";
import { PageLink } from "@/components/page-link";
import { useSnapshot } from "@/lib/hooks/use-snapshot";

/** Said where servers are open and the background service does not run. */
export function NotWatched() {
  const { note } = useSnapshot().service;
  if (!note) return null;
  return (
    <Callout tone="warn" title="Nobody watches">
      <p>{note}</p>
      <PageLink to="/health/service" className="mt-1 inline-block text-fg-1 underline underline-offset-2">
        See the service
      </PageLink>
    </Callout>
  );
}
