import { Server as Icon } from "lucide-react";
import { Callout } from "@/components/callout";
import { Empty } from "@/components/empty";
import { Looked } from "@/components/looked";
import { Page } from "@/components/page";
import type { ServersUse } from "@/lib/api";
import { useServersUse } from "@/lib/hooks/use-kept";
import type { PageProps } from "@/lib/page-props";
import { count } from "@/lib/utils";
import { UseTable } from "./table";

/** Which servers do nothing. No button here ends one: that is on the server's own page, with its question. */
export function Use({ page }: PageProps) {
  const look = useServersUse();
  return (
    <Page title={page.title} question={page.question}>
      <Looked look={look} act="Look now" asking={look.said ? "Looking at the servers." : "Reading what was seen."}>
        {look.said ? watching(look.said) : undefined}
      </Looked>
      {look.said && <Said said={look.said} />}
    </Page>
  );
}

const watching = ({ watch, idle_minutes }: ServersUse) =>
  watch
    ? `A server that did nothing for ${idle_minutes} minutes is called idle. anyrig only says so and never ends it.`
    : "Nobody watches by itself, because usage.watch is off in the settings.";

function Said({ said: { servers, idle_price, hint } }: { said: ServersUse }) {
  // Nobody pays for an own server that does nothing.
  const idle = servers.filter((one) => one.stands.is === "idle" && !one.is_own).length;
  if (servers.length === 0) return <Empty icon={Icon} title="No open server">Only a server that runs can be looked at.</Empty>;
  return (
    <div className="flex flex-col gap-4">
      {idle > 0 && (
        <Callout tone="warn" title={`${count(idle, "server")} ${idle === 1 ? "does" : "do"} nothing. Together: ${idle_price}.`}>
          Open one to see its last hours, and to end it.
        </Callout>
      )}
      {hint && <p className="text-fg-2">{hint}</p>}
      <UseTable servers={servers} />
    </div>
  );
}
