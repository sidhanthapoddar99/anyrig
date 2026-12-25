import { SearchX, Server as Icon } from "lucide-react";
import { useState } from "react";
import { PageLink } from "@/components/page-link";
import { Ending } from "@/components/act/ending";
import { Empty } from "@/components/empty";
import { Jobs } from "@/components/list/jobs";
import { OpenServers, PastServers } from "@/components/list/servers";
import { Page } from "@/components/page";
import { NotWatched } from "@/components/not-watched";
import { Unread } from "@/components/unread";
import { Button, buttonLook } from "@/components/ui/button";
import type { Server } from "@/lib/api";
import { useFilters } from "@/lib/hooks/use-filters";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { count } from "@/lib/utils";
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
  return (
    <Page
      title={page.title}
      question={page.question}
      side={
        <PageLink to="/servers/start" className={buttonLook({ look: "main" })}>
          Start a server
        </PageLink>
      }
    >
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
          anyrig has no open server. One that was started elsewhere shows under On the accounts.
        </Empty>
      )}
      {servers.length > 0 && <Running servers={servers} />}
      <NotWatched />
      <Jobs />
    </Page>
  );
}

/** The list, and the way to end several of them at once: picked one by one, and only those in sight. */
function Running({ servers }: { servers: Server[] }) {
  const shown = useFiltered(servers);
  const [marked, setMarked] = useState<string[]>([]);
  const [ending, setEnding] = useState<string[] | null>(null);
  const picked = shown.filter((server) => server.mine && marked.includes(server.id)).map((server) => server.id);
  const onPick = (id: string) => setMarked(picked.includes(id) ? picked.filter((one) => one !== id) : [...picked, id]);
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <ServerFilters servers={servers} />
        <Button disabled={picked.length === 0} onClick={() => setEnding(picked)}>
          {picked.length === 0 ? "End the picked ones" : `End ${count(picked.length, "server")}`}
        </Button>
      </div>
      {shown.length > 0 ? <OpenServers servers={shown} picking={{ picked, onPick }} /> : <NoMatch />}
      {ending && <Ending ids={ending} onNo={() => setEnding(null)} />}
    </div>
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
