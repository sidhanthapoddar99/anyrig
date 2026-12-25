import { useState } from "react";
import { EndingKept } from "@/components/act/ending-kept";
import { Badge } from "@/components/badge";
import { Callout } from "@/components/callout";
import { CopyText } from "@/components/copy-text";
import { Facts } from "@/components/facts";
import { type Column, DataTable } from "@/components/list/data-table";
import { RowLink } from "@/components/list/row-link";
import { Distance, Moment } from "@/components/moment";
import { NoSuch } from "@/components/no-such";
import { Page, Part } from "@/components/page";
import { Button } from "@/components/ui/button";
import { UnreadKept } from "@/components/unread-kept";
import { endFleet, type Fleet, type Member, showFleet, type Task } from "@/lib/api";
import { useKept } from "@/lib/hooks/use-kept";
import { useProviderTitle } from "@/lib/hooks/use-snapshot";
import { fleetSays, MEMBER_SAYS, servers, TASK_SAYS, workLeft } from "@/lib/kept-state";
import { money, price } from "@/lib/money";

/** Everything about one fleet. */
export function FleetPage({ id }: { id: string }) {
  const { said, wrong } = useKept(["fleet", id], (signal) => showFleet(id, signal));
  if (said) return <One fleet={said.fleet} />;
  if (wrong?.cause === "not-found") return <NoSuch what="fleet" listed="/servers/fleets" />;
  return (
    <Page title="Fleet" width="overview">
      <UnreadKept wrong={wrong} />
    </Page>
  );
}

export function One({ fleet }: { fleet: Fleet }) {
  const says = fleetSays(fleet);
  const title = useProviderTitle();
  const isOpen = fleet.state === "starting" || fleet.state === "running";
  return (
    <Page
      title={fleet.name}
      question={fleet.description || "How do these servers work as one?"}
      mark={<Badge tone={says.tone}>{says.word}</Badge>}
      side={isOpen && <End fleet={fleet} />}
      width="overview"
    >
      {fleet.why && (
        <Callout tone="warn" title={fleet.why}>
          {fleet.state === "gone" ? "Every server of it is gone." : "The servers that run still end by themselves."}
        </Callout>
      )}
      <Part title="How it stands">
        <Facts
          facts={[
            ["Servers", `${fleet.running} of ${fleet.wanted} run`],
            ["Lost", fleet.lost + fleet.replaces > 0 ? `${fleet.lost}, and ${fleet.replaced} replaced of at most ${fleet.replaces}` : null],
            ["Work", workLeft(fleet)],
            ["Cost so far", fleet.cost_so_far === null ? "not known" : money(fleet.cost_so_far)],
            ["Never more than", price(fleet.max_usd)],
            ["Price", `${price(fleet.price_per_hour)} an hour for all that run`],
            ["Ends", fleet.state === "gone" ? null : <Moment key="end" at={fleet.end} />],
            ["Each server", `${fleet.server_type} in ${fleet.region} at ${title(fleet.provider)}, ${fleet.capacity}`],
            ["Account", fleet.account],
            ["Project", fleet.project ?? "No project"],
            ["Record", <span key="record" className="font-mono text-xs">{fleet.id}</span>],
          ]}
        />
      </Part>
      <Part title="Its servers">
        <DataTable label="Its servers" columns={MEMBERS} rows={fleet.members} rowId={(one) => one.id} />
      </Part>
      {fleet.task_list.length > 0 && (
        <Part title="Its tasks">
          <p className="text-fg-2">A task runs again on another server when its own is lost.</p>
          <DataTable label="Its tasks" columns={TASKS} rows={fleet.task_list} rowId={(one) => String(one.number)} />
          {fleet.output_folder && <CopyText text={fleet.output_folder} what="the folder with their output" />}
        </Part>
      )}
    </Page>
  );
}

const MEMBERS: Column<Member>[] = [
  { head: "Server", cell: (one) => <RowLink to={`/server/${one.id}`}>{one.name}</RowLink> },
  { head: "State", cell: ({ state }) => <Badge tone={MEMBER_SAYS[state].tone}>{MEMBER_SAYS[state].word}</Badge> },
  { head: "Task", number: true, cell: (one) => one.task ?? "none" },
  { head: "Ends", number: true, cell: (one) => (one.proved_end ? <Distance at={one.proved_end} /> : "not proved") },
];

const TASKS: Column<Task>[] = [
  { head: "Task", cell: (one) => `${one.number}` },
  { head: "Result", cell: ({ state }) => <Badge tone={TASK_SAYS[state].tone}>{TASK_SAYS[state].word}</Badge> },
  { head: "Command", cell: (one) => <span className="font-mono text-xs">{one.words.join(" ")}</span> },
  { head: "Exit code", number: true, cell: (one) => one.code ?? "none" },
  { head: "Tries", number: true, cell: (one) => one.tries },
];

function End({ fleet }: { fleet: Fleet }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button onClick={() => setOpen(true)}>End all</Button>
      {open && (
        <EndingKept
          title={`End fleet ${fleet.name}`}
          yes="End all of them"
          name={fleet.name}
          end={(typed) => endFleet(fleet.id, typed)}
          onClose={() => setOpen(false)}
        >
          <p>
            This ends {servers(fleet.running)}. What is on them is lost, and tasks that are not done are given up.
          </p>
        </EndingKept>
      )}
    </>
  );
}
