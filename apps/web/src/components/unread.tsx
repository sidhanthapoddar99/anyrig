import { PageLink } from "@/components/page-link";
import { useSnapshot } from "@/lib/hooks/use-snapshot";

/** Says how many open servers are missing in a list, because their records cannot be read. */
export function Unread() {
  const { servers, open_servers } = useSnapshot();
  const missing = open_servers - servers.filter((server) => server.open).length;
  if (missing <= 0) return null;
  return (
    <p className="text-warn">
      {missing === 1 ? "1 open server is" : `${missing} open servers are`} not in this list, because the record cannot be
      read.{" "}
      <PageLink to="/health/problems" className="underline underline-offset-2">
        See what to do
      </PageLink>
    </p>
  );
}
