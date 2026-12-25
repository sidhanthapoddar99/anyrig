import { useState } from "react";
import { Ending } from "@/components/act/ending";
import { KeepDisk } from "@/components/act/keep-disk";
import { Longer } from "@/components/act/longer";
import { Badge, Tag } from "@/components/badge";
import { Callout, Problem } from "@/components/callout";
import { Facts } from "@/components/facts";
import { Copies } from "@/components/list/copies";
import { Jobs } from "@/components/list/jobs";
import { Runs } from "@/components/list/runs";
import { Distance, Moment } from "@/components/moment";
import { NoSuch } from "@/components/no-such";
import { Page, Part } from "@/components/page";
import { Button } from "@/components/ui/button";
import type { Server } from "@/lib/api";
import { useProviderTitle, useSnapshot } from "@/lib/hooks/use-snapshot";
import { money } from "@/lib/money";
import { costOf, hourOf } from "@/lib/server-money";
import { endOf, serverSays } from "@/lib/server-state";
import { useNow } from "@/lib/stores/clock";
import { startedFor } from "@/lib/fleets-state";
import { endedHow, warningOf } from "@/lib/taking";
import { UseOfServer } from "./components/use";

const NOT_KNOWN = "not known";

/** Everything about one server. */
export function ServerPage({ id }: { id: string }) {
  const { servers, runs, copies, problems } = useSnapshot();
  const now = useNow();
  const server = servers.find((one) => one.id === id);
  if (!server) return <NoSuch what="server" listed="/servers/running" />;
  const says = serverSays(server, now);
  const problem = problems.find((one) => one.server === id);
  const its = { runs: runs.filter((run) => run.server === id), copies: copies.filter((copy) => copy.server === id) };
  return (
    <Page
      title={server.name}
      question={server.description || "What is it, what does it cost, and when does it end?"}
      mark={<Badge tone={says.tone}>{says.label}</Badge>}
      side={server.open && server.mine && <Acts server={server} />}
      width="overview"
    >
      {problem && <Problem problem={problem} here />}
      {!problem && says.means && <Callout tone={says.tone} title={says.means} />}
      {server.open && !server.mine && (
        <p className="text-fg-2">Another computer asked for this server, so only that one can let it run longer or end it.</p>
      )}
      <Jobs server={server.id} />
      <Part title="End and cost">
        <EndAndCost server={server} />
      </Part>
      <UseOfServer server={server} />
      <Part title="Machine">
        <Machine server={server} />
      </Part>
      <Part title="Commands">
        {its.runs.length > 0 ? <Runs runs={its.runs} /> : <p className="text-fg-2">No command ran on it.</p>}
      </Part>
      <Part title="Copies">
        {its.copies.length > 0 ? <Copies copies={its.copies} /> : <p className="text-fg-2">Nothing was copied.</p>}
      </Part>
    </Page>
  );
}

/** More time and the end. Only for a server that this computer asked for. */
function Acts({ server }: { server: Server }) {
  const [ending, setEnding] = useState(false);
  return (
    <div className="flex gap-2">
      <Longer server={server} />
      {/* A session without ssh, such as one at Colab, has no disk that its provider could keep. */}
      {server.has_ssh && <KeepDisk server={server} />}
      <Button onClick={() => setEnding(true)}>End it</Button>
      {ending && <Ending ids={[server.id]} onNo={() => setEnding(false)} />}
    </div>
  );
}

function EndAndCost({ server }: { server: Server }) {
  const { at, proved } = endOf(server);
  const isPast = useNow() >= Date.parse(at);
  const end = proved ? (
    <>
      <Moment at={at} /> (<Distance at={at} />)
    </>
  ) : (
    <>
      not proved, planned for <Moment at={at} />
    </>
  );
  const aside = server.still_reserved === null ? NOT_KNOWN : money(server.still_reserved);
  return (
    <Facts
      facts={[
        ["Started", <Moment key="started" at={server.started_at} />],
        [server.is_end_unknown ? "Gone, at the latest" : "Gone", server.open ? null : <Moment at={server.gone_at} />],
        [proved && isPast ? "Had to end" : "Ends by itself", server.open ? end : null],
        [server.open ? "Cost so far" : "Cost", costOf(server)],
        ["Price per hour", hourOf(server)],
        ["Taken back", server.taking?.notice ? <Moment key="taken" at={server.taking.notice} /> : null],
        ["Warning before it is taken back", warningOf(server)],
        ["Ended", endedHow(server)],
        [
          "Money set aside",
          server.open ? (
            <span key="aside">
              {aside}, for the time until <Moment at={server.reserved_end} />
            </span>
          ) : null,
        ],
      ]}
    />
  );
}

function Machine({ server }: { server: Server }) {
  const title = useProviderTitle();
  const labels = Object.entries(server.labels);
  return (
    <Facts
      facts={[
        ["Type", server.server_type],
        ["Region", server.region],
        // Said only where something that a person expects is missing.
        ["ssh", server.has_ssh === false ? "None. anyrig exec, push and pull work, and a shell does not" : null],
        ["Capacity", server.capacity === "spot" ? "Spot: cheaper, and the provider can take it back" : "On demand"],
        ["Provider", title(server.provider)],
        ["Account", server.account ?? "It is not in config.toml any more"],
        ["Profile", server.profile],
        ["Account ID", server.account_id],
        ["ID at the provider", server.provider_id ?? NOT_KNOWN],
        ["Started for", server.started_for && startedFor(server.started_for)],
        ["Why there", server.chosen_because],
        ["Project", server.project ?? "No project"],
        [
          "Labels",
          labels.length > 0 ? (
            <span key="labels" className="flex flex-wrap gap-1.5">
              {labels.map(([name, value]) => (
                <Tag key={name}>
                  {name}: {value}
                </Tag>
              ))}
            </span>
          ) : (
            "None"
          ),
        ],
        ["Asked for by", server.mine ? "This computer" : `Another computer, ${server.requester}`],
        ["Record", <span key="record" className="font-mono text-xs">{server.id}</span>],
      ]}
    />
  );
}
