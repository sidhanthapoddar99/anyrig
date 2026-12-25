import { type Column, DataTable } from "@/components/list/data-table";
import { RowLink } from "@/components/list/row-link";
import type { Report, ReportRow } from "@/lib/api";
import { spent } from "@/lib/limits";
import { money } from "@/lib/money";
import { net } from "@/lib/net";

/** A month of servers is counted in hours, and never breaks over two lines. */
const hours = (seconds: number) => `${Math.floor(seconds / 3600).toLocaleString("en")}h\u00a0${String(Math.floor(seconds / 60) % 60).padStart(2, "0")}m`;

const TOTAL = "All together";

/** The rows of a report, with the service's own total as the last one. */
export function ReportTable({ said }: { said: Report }) {
  if (said.rows.length === 0) return <p className="text-fg-2">Nothing ran and nothing was kept in that month.</p>;
  const rows = [...said.rows, { ...said.total, name: TOTAL }];
  const columns: Column<ReportRow>[] = [
    { head: "Name", cell: (row) => (row.server ? <RowLink to={`/server/${row.server}`}>{row.name}</RowLink> : row.name) },
    { head: "Servers", number: true, cell: (row) => row.servers },
    { head: "Time", number: true, cell: (row) => hours(row.seconds) },
    { head: "Cost", number: true, cell: (row) => spent(row.cost, row.at_least) },
  ];
  if (rows.some((row) => row.kept > 0)) {
    columns.push({ head: "Of it kept", number: true, cell: (row) => (row.kept > 0 ? money(row.kept_cost) : "–") });
  }
  // A column that would say nothing in any line is left out.
  const knowsIdle = said.rows.some((row) => row.idle !== null);
  if (knowsIdle) {
    columns.push(
      { head: "Idle", number: true, cell: ({ idle }) => idle?.time_words ?? "not known" },
      { head: "Idle cost", number: true, cell: ({ idle }) => idle?.cost_words ?? "not known" },
    );
  }
  if (rows.some((row) => row.waiting !== null)) {
    columns.push({ head: "Waited in a pool", number: true, cell: ({ waiting }) => waiting?.text ?? "–" });
  }
  if (rows.some((row) => row.before !== null)) {
    columns.push({ head: "The time before", number: true, cell: ({ before }) => (before === null ? "–" : money(before)) });
  }
  if (rows.some((row) => row.units.length > 0)) {
    columns.push({ head: "Units", number: true, cell: ({ units }) => units.map((its) => its.text).join(" + ") || "–" });
  }
  if (rows.some((row) => row.billed !== null)) {
    columns.push({ head: "The bill", number: true, cell: ({ billed }) => (billed ? net(billed) : "–") });
  }
  return (
    <div className="flex flex-col gap-3">
      <DataTable label={`Cost by ${said.by}`} columns={columns} rows={rows} rowId={(row) => row.server ?? row.kept_id ?? row.name} needs="much" />
      <p className="text-fg-2">
        Days and months are cut in {said.zone}.
        {!knowsIdle && " How long the servers stood idle is not known."}
        {knowsIdle &&
          said.total.idle?.at_least !== false &&
          " Nobody saw some of the time. It counts neither as idle nor as busy, so the servers may have stood idle for longer."}
        {said.at_least && " The cost of something cannot be told, so the sum is the least it can be. To see the past ones: anyrig cost --not-known"}
      </p>
    </div>
  );
}
