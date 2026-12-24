import type { Copy } from "@/lib/api";
import { size } from "@/lib/size";
import { Moment } from "../moment";
import { type Column, DataTable } from "./data-table";

const path = (text: string) => <span className="font-mono text-xs leading-5">{text}</span>;

export const DIRECTION = { push: "To the server", pull: "From the server" } as const;

const COLUMNS: Column<Copy>[] = [
  { head: "From", cell: (copy) => path(copy.from) },
  { head: "To", cell: (copy) => path(copy.to) },
  { head: "Direction", cell: (copy) => DIRECTION[copy.direction] },
  { head: "Server", cell: (copy) => copy.server_name ?? "not known" },
  { head: "Size", number: true, cell: (copy) => (copy.bytes === null ? "not known" : size(copy.bytes)) },
  { head: "Started", cell: (copy) => <Moment at={copy.started_at} /> },
  { head: "Ended", cell: (copy) => <Moment at={copy.ended_at} unknown="not yet, or not known" /> },
];

/** Files that went to a server or came from one. */
export const Copies = ({ copies }: { copies: Copy[] }) => (
  <DataTable label="Copies" columns={COLUMNS} rows={copies} rowId={(copy) => copy.id} needs="much" />
);
