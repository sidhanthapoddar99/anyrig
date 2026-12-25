import { Badge } from "@/components/badge";
import { type Column, DataTable } from "@/components/list/data-table";
import { RowLink } from "@/components/list/row-link";
import type { ServerUse } from "@/lib/api";
import { price } from "@/lib/money";
import { saysOfUse } from "@/lib/use-state";

const COLUMNS: Column<ServerUse>[] = [
  { head: "Name", cell: (one) => <RowLink to={`/server/${one.server}`}>{one.name}</RowLink> },
  {
    head: "Use",
    cell: (one) => {
      const says = saysOfUse(one);
      return (
        <>
          <Badge tone={says.tone}>{says.word}</Badge>
          {one.stands.why && <span className="mt-1 block text-xs text-fg-2">{one.stands.why}</span>}
        </>
      );
    },
  },
  { head: "CPU", number: true, cell: (one) => one.words.cpu },
  { head: "Memory", number: true, cell: (one) => one.words.memory },
  { head: "GPU", number: true, cell: (one) => one.words.gpu },
  { head: "Disk", number: true, cell: (one) => one.words.disk },
  { head: "Network", number: true, cell: (one) => one.words.network },
  { head: "Per hour", number: true, cell: (one) => price(one.price_per_hour) },
  { head: "Looked", number: true, cell: (one) => one.words.looked },
];

/** The servers as the service orders them: the idle ones first, the most expensive on top. */
export const UseTable = ({ servers }: { servers: ServerUse[] }) => (
  <DataTable label="Use of the servers" columns={COLUMNS} rows={servers} rowId={(one) => one.server} needs="much" />
);
