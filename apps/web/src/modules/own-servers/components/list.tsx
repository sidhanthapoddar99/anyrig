import { Badge } from "@/components/badge";
import { type Column, DataTable } from "@/components/list/data-table";
import { Moment } from "@/components/moment";
import type { OwnServer } from "@/lib/api";
import { money, price } from "@/lib/money";
import { load, OWN_SAYS } from "@/lib/own-state";
import { size } from "@/lib/size";

const MIB = 1024 * 1024;
const room = (mib: number | null) => (mib === null ? "not known" : size(mib * MIB));

const COLUMNS: Column<OwnServer>[] = [
  {
    head: "Name",
    cell: (server) => (
      <>
        {server.name}
        {server.description && <span className="block text-xs text-fg-2">{server.description}</span>}
      </>
    ),
  },
  {
    head: "State",
    cell: ({ state }) => <Badge tone={OWN_SAYS[state].tone}>{OWN_SAYS[state].word}</Badge>,
  },
  {
    head: "Address",
    cell: (server) => (
      <>
        <span className="font-mono text-xs wrap-anywhere">{server.ssh ?? "not known"}</span>
        {server.via && <span className="block text-xs text-fg-2">Through {server.via}</span>}
        {server.tunnel && <span className="block text-xs text-fg-2">Through {server.tunnel}</span>}
      </>
    ),
  },
  {
    head: "Has",
    cell: (server) => (
      <>
        {server.has ?? "not known"}
        {server.system && <span className="block text-xs text-fg-2">{server.system}</span>}
      </>
    ),
  },
  {
    head: "Free",
    cell: ({ free_disk_mib: disk, free_memory_mib: memory }) =>
      disk === null && memory === null ? (
        "not known"
      ) : (
        <>
          Disk {room(disk)}
          <span className="block text-xs text-fg-2">Memory {room(memory)}</span>
        </>
      ),
  },
  { head: "Load", number: true, cell: (server) => (server.load_percent === null ? "not known" : load(server.load_percent)) },
  { head: "Last answer", cell: (server) => <Moment at={server.checked_at} unknown="never" /> },
  { head: "Open commands", number: true, cell: (server) => server.open_runs },
  {
    head: "Own cost",
    number: true,
    cell: (server) => (
      <>
        {server.cost === null ? "not known" : money(server.cost)}
        <span className="block text-xs text-fg-2">
          {server.price_per_hour === null ? "free" : `${price(server.price_per_hour)}/h`}
        </span>
      </>
    ),
  },
];

/** Each server with what it last said about itself. Nothing here can start or end one. */
export const List = ({ servers }: { servers: OwnServer[] }) => (
  <DataTable label="Own servers" columns={COLUMNS} rows={servers} rowId={(server) => server.name} needs="most" />
);
