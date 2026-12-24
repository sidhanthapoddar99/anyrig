import type { Copy } from "@/lib/api";
import { copySays } from "@/lib/copy-state";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { size } from "@/lib/size";
import { Badge } from "../badge";
import { Moment } from "../moment";
import { type Column, DataTable } from "./data-table";

const path = (text: string) => <span className="font-mono text-xs leading-5">{text}</span>;

export const DIRECTION = { push: "To the server", pull: "From the server" } as const;

/** `open` holds the servers that may still be there. */
const columns = (open: Set<string>): Column<Copy>[] => [
  { head: "From", cell: (copy) => path(copy.from) },
  { head: "To", cell: (copy) => path(copy.to) },
  {
    head: "Result",
    cell: (copy) => {
      const says = copySays(copy, open.has(copy.server));
      return <Badge tone={says.tone}>{says.is}</Badge>;
    },
  },
  { head: "Direction", cell: (copy) => DIRECTION[copy.direction] },
  { head: "Server", cell: (copy) => copy.server_name ?? "not known" },
  { head: "Files", number: true, cell: (copy) => copy.files ?? "not known" },
  { head: "Size", number: true, cell: (copy) => (copy.bytes === null ? "not known" : size(copy.bytes)) },
  { head: "Started", cell: (copy) => <Moment at={copy.started_at} /> },
  { head: "Ended", cell: (copy) => <Moment at={copy.ended_at} unknown="not yet, or not known" /> },
];

/** Files that went to a server or came from one. */
export function Copies({ copies }: { copies: Copy[] }) {
  const open = new Set(useSnapshot().servers.flatMap((server) => (server.open ? [server.id] : [])));
  return <DataTable label="Copies" columns={columns(open)} rows={copies} rowId={(copy) => copy.id} needs="much" />;
}
