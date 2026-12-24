import { useNow } from "@/lib/stores/clock";
import type { Server } from "@/lib/api";
import { useProviderTitle } from "@/lib/hooks/use-snapshot";
import { money, price } from "@/lib/money";
import { endOf, serverSays } from "@/lib/server-state";
import { between } from "@/lib/time";
import { Badge } from "../badge";
import { Distance, Moment, Whole } from "../moment";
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

/** Servers that may still bill. */
export function OpenServers({ servers }: { servers: Server[] }) {
  const now = useNow();
  const columns: Column<Server>[] = [
    name,
    {
      head: "State",
      cell: (server) => {
        const says = serverSays(server, now);
        return <Badge tone={says.tone}>{says.label}</Badge>;
      },
    },
    {
      head: "Ends",
      cell: (server) => (
        <>
          <Distance at={endOf(server)} />
          <span className="block text-xs text-fg-2">
            <Moment at={endOf(server)} />
          </span>
        </>
      ),
    },
    cost,
    hourly,
    ...useWhere(),
  ];
  return <DataTable label="Open servers" columns={columns} rows={servers} rowId={(server) => server.id} needs="much" />;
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
