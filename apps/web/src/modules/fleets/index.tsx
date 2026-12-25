import { Boxes } from "lucide-react";
import { Badge } from "@/components/badge";
import { CopyText } from "@/components/copy-text";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { RowLink } from "@/components/list/row-link";
import { Distance } from "@/components/moment";
import { Page } from "@/components/page";
import { UnreadList } from "@/components/unread-list";
import { type Fleet, listFleets } from "@/lib/api";
import { useFleets } from "@/lib/hooks/use-fleets";
import { fleetSays, workLeft } from "@/lib/fleets-state";
import { money, price } from "@/lib/money";
import type { PageProps } from "@/lib/page-props";

const START = "anyrig fleets start bench --count 10 --type t3.small --max-usd 5 --each -- ./bench.sh";

/** Every fleet of this computer, newest first. */
export function Fleets({ page }: PageProps) {
  const { said, wrong } = useFleets(["fleets"], listFleets);
  return (
    <Page title={page.title} question={page.question}>
      <UnreadList wrong={wrong} problems={said?.problems} />
      {said && <All fleets={said.fleets} />}
    </Page>
  );
}

const COLUMNS: Column<Fleet>[] = [
  { head: "Fleet", cell: (one) => <RowLink to={`/fleet/${one.id}`}>{one.name}</RowLink> },
  { head: "State", cell: (one) => <Badge tone={fleetSays(one).tone}>{fleetSays(one).word}</Badge> },
  { head: "Wanted", number: true, cell: (one) => one.wanted },
  { head: "Running", number: true, cell: (one) => one.running },
  { head: "Work left", cell: workLeft },
  {
    head: "Cost so far",
    number: true,
    cell: (one) => (
      <>
        {one.cost_so_far === null ? "not known" : money(one.cost_so_far)}
        <span className="block text-xs text-fg-2">of at most {price(one.max_usd)}</span>
      </>
    ),
  },
  { head: "Ends", number: true, cell: (one) => (one.state === "gone" ? "over" : <Distance at={one.end} />) },
];

export const All = ({ fleets }: { fleets: Fleet[] }) =>
  fleets.length > 0 ? (
    <DataTable label="Fleets" columns={COLUMNS} rows={fleets} rowId={(one) => one.id} needs="much" />
  ) : (
    <Empty icon={Boxes} title="There was no fleet yet" action={<CopyText text={START} what="the command" />}>
      A fleet is a number of servers of one kind with one limit in dollars. Start one in a terminal. It shows the price
      and asks first.
    </Empty>
  );
