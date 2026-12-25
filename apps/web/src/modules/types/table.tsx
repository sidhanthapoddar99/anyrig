import { type Column, DataTable } from "@/components/list/data-table";
import { RowLink } from "@/components/list/row-link";
import type { Offered } from "@/lib/api";
import { changeForm } from "@/lib/stores/start-form";

const COLUMNS: Column<Offered>[] = [
  {
    head: "Type",
    cell: ({ server_type, account, region, capacity }) => (
      <RowLink to="/servers/start" onClick={() => changeForm({ server_type, account, region, capacity })}>
        {server_type}
      </RowLink>
    ),
  },
  { head: "CPUs", number: true, cell: (one) => one.has.cpus },
  { head: "Memory", number: true, cell: (one) => one.has.memory },
  { head: "GPU", cell: (one) => one.has.gpus },
  { head: "Built as", cell: (one) => one.has.arch },
  {
    head: "Price",
    number: true,
    cell: (one) => (
      <>
        {one.price}
        {/* The provider can take a spot server back, so its price never stands there without that word. */}
        {one.capacity === "spot" && <span className="block text-xs text-fg-2">spot</span>}
      </>
    ),
  },
  {
    head: "Account",
    cell: (one) => (
      <>
        {one.account}
        <span className="block text-xs text-fg-2">{one.region}</span>
      </>
    ),
  },
];

/** The types, cheapest first. A row leads to the form of a new server, with its type in it. */
export const TypeTable = ({ types }: { types: Offered[] }) => (
  <DataTable
    label="Machine types"
    columns={COLUMNS}
    rows={types}
    rowId={(one) => `${one.account} ${one.region} ${one.capacity} ${one.server_type}`}
    needs="much"
  />
);
