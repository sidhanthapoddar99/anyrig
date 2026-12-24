import { SearchX } from "lucide-react";
import { ConfigProblem } from "@/components/config-problem";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { FilterBar, Find } from "@/components/list/filters";
import { Page } from "@/components/page";
import type { Setting } from "@/lib/api";
import { matches } from "@/lib/filter";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useFilters } from "@/lib/hooks/use-filters";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { valueText } from "@/lib/setting-text";

const mono = (text: string) => <span className="font-mono text-xs">{text}</span>;

const COLUMNS: Column<Setting>[] = [
  { head: "Setting", cell: (setting) => mono(setting.key) },
  { head: "Value", cell: (setting) => mono(valueText(setting.value, setting.money)) },
  { head: "Comes from", cell: (setting) => (setting.line === null ? "anyrig's default" : `config.toml, line ${setting.line}`) },
];

/** Every value that counts now, with the place it comes from. */
export function InForce({ page }: PageProps) {
  const { settings } = useSnapshot();
  const { filters, set, clear } = useFilters();
  const unknown = useConfigProblems().length > 0;
  const shown = settings.in_force.filter((setting) =>
    matches(filters.find ?? "", [setting.key, valueText(setting.value, setting.money)]),
  );
  return (
    <Page title={page.title} question={page.question} width="overview">
      <div className="flex flex-col gap-4">
        <ConfigProblem />
        <p className="text-fg-2">
          The file is <span className="font-mono text-xs wrap-anywhere">{settings.file}</span>.
        </p>
        {!unknown && (
          <FilterBar active={filters.find !== undefined} onClear={clear}>
            <Find what="Find a setting" value={filters.find} onChange={(value) => set("find", value)} />
          </FilterBar>
        )}
        {unknown ? null : shown.length > 0 ? (
          <DataTable label="Settings in force" columns={COLUMNS} rows={shown} rowId={(setting) => setting.key} needs="little" />
        ) : (
          <Empty icon={SearchX} title="No setting fits" />
        )}
      </div>
    </Page>
  );
}
