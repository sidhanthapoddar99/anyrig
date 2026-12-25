import { Badge } from "@/components/badge";
import { type Column, DataTable } from "@/components/list/data-table";
import { RowLink } from "@/components/list/row-link";
import type { ServerUse } from "@/lib/api";
import { joined } from "@/lib/joined";
import { saysOfUse } from "@/lib/use-state";

const COLUMNS: Column<ServerUse>[] = [
  { head: "Name", cell: (one) => <RowLink to={one.is_own ? "/accounts/own-servers" : `/server/${one.server}`}>{one.name}</RowLink> },
  {
    head: "Use",
    cell: (one) => {
      const says = saysOfUse(one);
      return (
        <>
          <Badge tone={says.tone}>{says.word}</Badge>
          {says.more && <span className="mt-1 block text-xs text-fg-2">{says.more}</span>}
        </>
      );
    },
  },
  { head: "CPU", number: true, cell: (one) => one.words.cpu },
  { head: "Memory", number: true, cell: (one) => joined(one.words.memory) },
  { head: "GPU", number: true, cell: (one) => joined(one.words.gpu) },
  { head: "Disk", number: true, cell: (one) => joined(one.words.disk) },
  { head: "Network", number: true, cell: (one) => joined(one.words.network) },
  { head: "Per hour", number: true, cell: (one) => one.price },
  { head: "Looked", number: true, cell: (one) => one.words.looked },
];

/** The servers as the service orders them: the idle ones first, the most expensive on top. */
export const UseTable = ({ servers }: { servers: ServerUse[] }) => (
  <DataTable label="Use of the servers" columns={COLUMNS} rows={servers} rowId={(one) => one.server} needs="much" />
);
