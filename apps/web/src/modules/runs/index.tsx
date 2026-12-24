import { SearchX, SquareTerminal } from "lucide-react";
import { Empty } from "@/components/empty";
import { Filter, FilterBar, Find } from "@/components/list/filters";
import { Runs } from "@/components/list/runs";
import { Page } from "@/components/page";
import { Button } from "@/components/ui/button";
import type { Run } from "@/lib/api";
import { choices, chosen, matches, NONE } from "@/lib/filter";
import { useFilters } from "@/lib/hooks/use-filters";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { commandLine, runSays } from "@/lib/run-state";

/** Every command that ran on a server. */
export function Commands({ page }: PageProps) {
  const { runs, servers } = useSnapshot();
  const { filters, set, clear } = useFilters();
  const { find, result, project } = filters;
  const open = new Set(servers.flatMap((server) => (server.open ? [server.id] : [])));
  const resultOf = (run: Run) => runSays(run, open.has(run.server)).is;
  const shown = runs.filter(
    (run) =>
      matches(find ?? "", [run.name, run.server_name, commandLine(run.command)]) &&
      chosen(result, resultOf(run)) &&
      chosen(project, run.project),
  );
  if (runs.length === 0) {
    return (
      <Page title={page.title} question={page.question}>
        <Empty icon={SquareTerminal} title="No command has run">
          A command that runs on a server shows here, with how it ended.
        </Empty>
      </Page>
    );
  }
  return (
    <Page title={page.title} question={page.question}>
      <div className="flex flex-col gap-4">
        <FilterBar active={[find, result, project].some((value) => value !== undefined)} onClear={clear}>
          <Find what="Find a command" value={find} onChange={(value) => set("find", value)} />
          <Filter
            name="Result"
            value={result}
            options={choices(runs.map(resultOf)).map((value) => ({ value, label: value }))}
            onChange={(value) => set("result", value)}
          />
          <Filter
            name="Project"
            value={project}
            options={choices(runs.map((run) => run.project)).map((value) => ({
              value,
              label: value === NONE ? "No project" : value,
            }))}
            onChange={(value) => set("project", value)}
          />
        </FilterBar>
        {shown.length > 0 ? (
          <Runs runs={shown} />
        ) : (
          <Empty icon={SearchX} title="No command fits" action={<Button onClick={clear}>Clear the filters</Button>} />
        )}
      </div>
    </Page>
  );
}
