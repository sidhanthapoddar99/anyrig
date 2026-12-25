import { type Column, DataTable } from "@/components/list/data-table";
import { RowLink } from "@/components/list/row-link";
import type { Offered } from "@/lib/api";
import { price } from "@/lib/money";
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
  {
    head: "Built as",
    cell: (one) => (
      <>
        {one.has.arch}
        {one.host && <span className="block text-xs text-fg-2">{one.host}</span>}
      </>
    ),
  },
  {
    head: "Price",
    number: true,
    cell: (one) => (
      <>
        {one.price}
        {/* The provider can take a spot server back, so its price never stands there without that word. */}
        {one.capacity === "spot" && <span className="block text-xs text-fg-2">spot</span>}
        {one.after_end_per_hour !== null && (
          <span className="block text-xs text-warn">{price(one.after_end_per_hour)}/h after its end</span>
        )}
        {one.old && <span className="block text-xs text-warn">{one.old} old</span>}
      </>
    ),
  },
  {
    head: "Account",
    cell: (one) => (
      <>
        {one.account}
        <span className="block text-xs text-fg-2">
          {one.region}
          {one.distance_km !== null && `, ${one.distance_km} km`}
        </span>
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
