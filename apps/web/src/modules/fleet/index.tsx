import { useState } from "react";
import { EndingWhole } from "@/components/act/ending-whole";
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
import { UnreadList } from "@/components/unread-list";
import { endFleet, type Fleet, type Member, showFleet, type Task } from "@/lib/api";
import { useFleets } from "@/lib/hooks/use-fleets";
import { useProviderTitle } from "@/lib/hooks/use-snapshot";
import { fleetSays, MEMBER_SAYS, PAID, servers, TASK_SAYS, workLeft } from "@/lib/fleets-state";
import { money, price } from "@/lib/money";

/** Everything about one fleet. */
export function FleetPage({ id }: { id: string }) {
  const { said, wrong } = useFleets(["fleet", id], (signal) => showFleet(id, signal));
  if (said) return <One fleet={said.fleet} />;
  if (wrong?.cause === "not-found") return <NoSuch what="fleet" listed="/servers/fleets" />;
  return (
    <Page title="Fleet" width="overview">
      <UnreadList wrong={wrong} />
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
            ["Each server", `${fleet.server_type} in ${fleet.region} at ${title(fleet.provider)}, ${PAID[fleet.paid]}`],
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
          <p className="text-fg-2">
            A task never runs on two servers at once. One whose server was lost in the middle does not run again by itself,
            unless the fleet was started so. Read what a task printed: anyrig jobs output and its job.
          </p>
          <DataTable label="Its tasks" columns={TASKS} rows={fleet.task_list} rowId={(one) => String(one.number)} />
        </Part>
      )}
    </Page>
  );
}

/** One that is gone ended sooner than it was allowed to live. */
const ends = ({ state, proved_end }: Member) => {
  if (state === "ended" || state === "lost") return "over";
  return proved_end ? <Distance at={proved_end} /> : "not proved";
};

const MEMBERS: Column<Member>[] = [
  { head: "Server", cell: (one) => <RowLink to={`/server/${one.id}`}>{one.name}</RowLink> },
  {
    head: "State",
    cell: ({ state, holds_results }) => (
      <>
        <Badge tone={MEMBER_SAYS[state].tone}>{MEMBER_SAYS[state].word}</Badge>
        {holds_results && (
          <span className="mt-1 block text-xs text-fg-2">
            What a task left on it did not come here, so it stays until the fleet ends.
          </span>
        )}
      </>
    ),
  },
  { head: "Task", number: true, cell: (one) => one.task ?? "none" },
  { head: "Ends", number: true, cell: ends },
];

const TASKS: Column<Task>[] = [
  { head: "Task", cell: (one) => `${one.number}` },
  {
    head: "Result",
    cell: ({ state, why }) => (
      <>
        <Badge tone={TASK_SAYS[state].tone}>{TASK_SAYS[state].word}</Badge>
        {why && <span className="mt-1 block text-xs text-fg-2">{why}</span>}
      </>
    ),
  },
  { head: "Command", cell: (one) => <span className="font-mono text-xs">{one.words.join(" ")}</span> },
  { head: "Job", cell: (one) => (one.job ? <CopyText text={one.job} what="the ID of its job" /> : "none") },
  { head: "Exit code", number: true, cell: (one) => one.code ?? "none" },
  { head: "Tries", number: true, cell: (one) => one.tries },
];

function End({ fleet }: { fleet: Fleet }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button onClick={() => setOpen(true)}>End all</Button>
      {open && (
        <EndingWhole
          title={`End fleet ${fleet.name}`}
          yes="End all of them"
          name={fleet.name}
          end={(typed) => endFleet(fleet.id, typed)}
          onClose={() => setOpen(false)}
        >
          <p>
            This ends {servers(fleet.running)}. What is on them is lost, and tasks that are not done are given up.
          </p>
        </EndingWhole>
      )}
    </>
  );
}
