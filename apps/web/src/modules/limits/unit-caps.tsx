import { type Column, DataTable } from "@/components/list/data-table";
import { Part } from "@/components/page";
import type { Units } from "@/lib/api";

const least = (one: Units, amount: string) => (one.at_least ? `at least ${amount}` : amount);

const COLUMNS: Column<Units>[] = [
  {
    head: "Account",
    cell: (one) => (
      <>
        {one.account}
        <span className="block text-xs text-fg-2">{one.unit ?? "units"}, this month</span>
      </>
    ),
  },
  { head: "Cap", number: true, cell: (one) => one.cap ?? "no cap" },
  { head: "Used", number: true, cell: (one) => least(one, one.used) },
  { head: "Set aside", number: true, cell: (one) => least(one, one.reserved) },
  { head: "Left", number: true, cell: (one) => one.left ?? (one.cap === null ? "–" : "cannot be told") },
];

/** Caps in what an account really pays with. They stand beside the caps in dollars and never replace them. */
export const UnitCaps = ({ units }: { units: Units[] }) => (
  <Part title="In units">
    <DataTable label="Caps in units" columns={COLUMNS} rows={units} rowId={(one) => one.account} needs="some" />
    <p className="text-fg-2">Set one in config.toml: units in the table of the account. The dollars of these units count above as well.</p>
  </Part>
);
