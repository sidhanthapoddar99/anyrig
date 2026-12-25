import type { Run } from "@/lib/api";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { commandLine, runSays } from "@/lib/run-state";
import { useNow } from "@/lib/stores/clock";
import { between, length } from "@/lib/time";
import { Badge } from "../badge";
import { Moment, Whole } from "../moment";
import { type Column, DataTable } from "./data-table";
import { RowLink } from "./row-link";

/** Commands that ran on servers. */
export function Runs({ runs }: { runs: Run[] }) {
  const now = useNow();
  const open = new Set(useSnapshot().servers.flatMap((server) => (server.open ? [server.id] : [])));
  const columns: Column<Run>[] = [
    {
      head: "Command",
      cell: (run) => (
        <>
          <RowLink to={`/run/${run.id}`}>
            <span className="line-clamp-2 font-mono text-xs leading-5">{commandLine(run.command)}</span>
          </RowLink>
          {run.project && <span className="block text-xs text-fg-2">{run.project}</span>}
        </>
      ),
    },
    {
      head: "Result",
      cell: (run) => {
        const says = runSays(run, open.has(run.server));
        return <Badge tone={says.tone}>{says.is}</Badge>;
      },
    },
    { head: "Server", cell: (run) => run.server_name ?? "not known" },
    { head: "Started", cell: (run) => <Moment at={run.started_at} /> },
    {
      head: "Took",
      cell: (run) => {
        if (run.ended_at) return <Whole>{between(run.started_at, run.ended_at)}</Whole>;
        if (runSays(run, open.has(run.server)).is !== "Running") return "not known";
        return (
          <>
            <Whole>{length(now - Date.parse(run.started_at))}</Whole> so far
          </>
        );
      },
    },
  ];
  return <DataTable label="Commands" columns={columns} rows={runs} rowId={(run) => run.id} />;
}
