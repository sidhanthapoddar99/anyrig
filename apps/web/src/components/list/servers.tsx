import { useNow } from "@/lib/stores/clock";
import type { Server } from "@/lib/api";
import { useProviderTitle } from "@/lib/hooks/use-snapshot";
import { money, price } from "@/lib/money";
import { serverSays } from "@/lib/server-state";
import { between } from "@/lib/time";
import { Badge } from "../badge";
import { Ends } from "../ends";
import { Moment, Whole } from "../moment";
import { type Column, DataTable } from "./data-table";
import { RowLink } from "./row-link";

const NOT_KNOWN = "not known";

const name: Column<Server> = {
  head: "Name",
  cell: (server) => (
    <>
      <RowLink to={`/server/${server.id}`}>{server.name}</RowLink>
      <span className="block text-xs text-fg-2 beside:ml-2 beside:inline">{server.project ?? "No project"}</span>
    </>
  ),
};

const cost: Column<Server> = {
  head: "Cost so far",
  number: true,
  cell: (server) => (server.cost_so_far === null ? NOT_KNOWN : money(server.cost_so_far)),
};

const hourly: Column<Server> = { head: "Per hour", number: true, cell: (server) => price(server.price_per_hour) };

function useWhere(): Column<Server>[] {
  const title = useProviderTitle();
  return [
    {
      head: "Machine",
      cell: (server) => (
        <>
          {server.server_type}
          <span className="block text-xs text-fg-2">
            {server.region}
            {server.capacity === "spot" && ", spot"}
          </span>
        </>
      ),
    },
    {
      head: "Account",
      cell: (server) => (
        <>
          {server.account ?? server.profile}
          <span className="block text-xs text-fg-2">{title(server.provider)}</span>
        </>
      ),
    },
  ];
}

/** Which servers are picked, and how to pick one or to let it go. */
export interface Picking {
  picked: string[];
  onPick: (id: string) => void;
}

/** One box for each server and none for all, so nobody ends one that they did not look at. */
const pick = ({ picked, onPick }: Picking): Column<Server> => ({
  head: "Pick",
  cell: (server) =>
    server.mine && (
      <input
        type="checkbox"
        className="relative z-10 block size-4 accent-main"
        aria-label={`Pick ${server.name}`}
        checked={picked.includes(server.id)}
        onChange={() => onPick(server.id)}
      />
    ),
});

interface Props {
  servers: Server[];
  picking?: Picking;
  label?: string;
}

/** Servers that may still bill, and beside them those of the same group that are gone. */
export function OpenServers({ servers, picking, label = "Open servers" }: Props) {
  const now = useNow();
  const columns: Column<Server>[] = [
    name,
    ...(picking ? [pick(picking)] : []),
    {
      head: "State",
      cell: (server) => {
        const says = serverSays(server, now);
        return <Badge tone={says.tone}>{says.label}</Badge>;
      },
    },
    { head: "Ends", cell: (server) => (server.open ? <Ends server={server} /> : <Moment at={server.gone_at} />) },
    cost,
    hourly,
    ...useWhere(),
  ];
  return <DataTable label={label} columns={columns} rows={servers} rowId={(server) => server.id} needs="much" />;
}

/** Servers that are gone. */
export function PastServers({ servers }: { servers: Server[] }) {
  const columns: Column<Server>[] = [
    name,
    { head: "Gone", cell: (server) => <Moment at={server.gone_at} /> },
    {
      head: "Ran for",
      cell: (server) => (server.started_at && server.gone_at ? <Whole>{between(server.started_at, server.gone_at)}</Whole> : NOT_KNOWN),
    },
    { ...cost, head: "Cost" },
    hourly,
    ...useWhere(),
  ];
  return <DataTable label="Past servers" columns={columns} rows={servers} rowId={(server) => server.id} needs="much" />;
}
