import { type Column, DataTable } from "@/components/list/data-table";
import { Part } from "@/components/page";
import type { Called, Checked } from "@/lib/api";

const COLUMNS: Column<Called>[] = [
  {
    head: "Calls",
    cell: (one) => (
      <>
        {one.name}
        <span className="block text-xs text-fg-2">{one.region}</span>
      </>
    ),
  },
  { head: "Last minute", number: true, cell: (one) => one.last_minute },
  { head: "Allowed a minute", number: true, cell: (one) => one.each_minute },
  {
    head: "How it stands",
    cell: (one) => <span className={one.holds_until ? "text-warn" : undefined}>{one.says}</span>,
  },
];

/** How close each login is to the calls that its provider allows. anyrig counts them itself, so nobody is asked. */
export function Calls({ said }: { said: Checked[] | null }) {
  const all = (said ?? []).filter((one) => one.calls.length > 0);
  if (all.length === 0) return null;
  return (
    <Part title="Calls to the providers">
      {all.map((one) => (
        <div key={one.account} className="flex flex-col gap-2">
          <p className="text-fg-2">
            {one.account}, counted for every anyrig on this computer. Whoever only looks waits first, and an end never
            waits.
          </p>
          <DataTable
            label={`Calls of ${one.account}`}
            columns={COLUMNS}
            rows={one.calls}
            rowId={(call) => `${call.region} ${call.name}`}
          />
        </div>
      ))}
    </Part>
  );
}
