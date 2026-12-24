import { PageLink } from "@/components/page-link";
import { SearchX, Server as Icon } from "lucide-react";
import { Empty } from "@/components/empty";
import { OpenServers, PastServers } from "@/components/list/servers";
import { Page } from "@/components/page";
import { Unread } from "@/components/unread";
import { Button, buttonLook } from "@/components/ui/button";
import { useFilters } from "@/lib/hooks/use-filters";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { ServerFilters, useFiltered } from "./filters";

const NoMatch = () => (
  <Empty icon={SearchX} title="No server fits" action={<Button onClick={useFilters().clear}>Clear the filters</Button>}>
    There are servers here, and the filters hide them all.
  </Empty>
);

/** The servers that may still bill. */
export function RunningServers({ page }: PageProps) {
  const { servers: all, open_servers } = useSnapshot();
  const servers = all.filter((server) => server.open);
  const shown = useFiltered(servers);
  return (
    <Page title={page.title} question={page.question}>
      <Unread />
      {open_servers === 0 && (
        <Empty
          icon={Icon}
          title="No open server"
          action={
            <PageLink to="/servers/past" className={buttonLook()}>
              See past servers
            </PageLink>
          }
        >
          anyrig has no open server. One that was started elsewhere does not show here.
        </Empty>
      )}
      {servers.length > 0 && (
        <div className="flex flex-col gap-4">
          <ServerFilters servers={servers} />
          {shown.length > 0 ? <OpenServers servers={shown} /> : <NoMatch />}
        </div>
      )}
    </Page>
  );
}

/** The servers that are gone. */
export function PastServersPage({ page }: PageProps) {
  const servers = useSnapshot().servers.filter((server) => !server.open);
  const shown = useFiltered(servers);
  return (
    <Page title={page.title} question={page.question}>
      {servers.length === 0 ? (
        <Empty icon={Icon} title="No past servers">
          A server moves here when its provider says that it is gone.
        </Empty>
      ) : (
        <div className="flex flex-col gap-4">
          <ServerFilters servers={servers} />
          {shown.length > 0 ? <PastServers servers={shown} /> : <NoMatch />}
        </div>
      )}
    </Page>
  );
}
