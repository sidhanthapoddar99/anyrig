import { Globe, SearchX } from "lucide-react";
import { Asked } from "@/components/asked";
import { Callout } from "@/components/callout";
import { ConfigProblem } from "@/components/config-problem";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { Filter, FilterBar, Find } from "@/components/list/filters";
import { Page } from "@/components/page";
import { Button } from "@/components/ui/button";
import { listRegions, type Region } from "@/lib/api";
import { choices, chosen, matches } from "@/lib/filter";
import { useFilters } from "@/lib/hooks/use-filters";
import { useLook } from "@/lib/hooks/use-look";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";

const COLUMNS: Column<Region>[] = [
  {
    head: "Region",
    cell: (one) => (
      <>
        {one.name}
        {one.is_home && <span className="block text-xs text-fg-2">the account's own</span>}
      </>
    ),
  },
  { head: "Place", cell: (one) => [one.place, one.country].filter(Boolean).join(", ") || "not known" },
  { head: "Turned on", cell: (one) => one.on },
  { head: "Types", number: true, cell: (one) => one.types_text },
  {
    head: "Cheapest GPU",
    cell: (one) => (
      <>
        {one.cheapest_gpu_text}
        {one.cheapest_gpu && <span className="block text-xs text-fg-2">{one.cheapest_gpu.server_type}</span>}
      </>
    ),
  },
  { head: "Account", cell: (one) => one.account },
];

/** Where the accounts can rent. A region that was never looked into says so, and not that it has nothing. */
export function RegionsPage({ page }: PageProps) {
  const { accounts } = useSnapshot();
  const { filters, set, clear } = useFilters();
  const look = useLook(["regions"], (signal, again) => listRegions(again, signal), accounts.length > 0);
  const all = look.said?.regions ?? [];
  const rows = all.filter(
    (one) => matches(filters.find ?? "", [one.name, one.place, one.country]) && chosen(filters.account, one.account),
  );
  const active = filters.find !== undefined || filters.account !== undefined;
  return (
    <Page title={page.title} question={page.question}>
      <ConfigProblem />
      {accounts.length === 0 ? (
        <Empty icon={Globe} title="Nobody was asked">
          No account is known here, and each one has its own regions.
        </Empty>
      ) : (
        <div className="flex flex-col gap-4">
          <p className="text-fg-2">
            The types of a region are known once somebody looked into it. anyrig never turns a region on, because that
            changes the account.
          </p>
          <FilterBar active={active} onClear={clear}>
            <Find what="Region or place" value={filters.find} onChange={(value) => set("find", value)} />
            <Filter
              name="Account"
              value={filters.account}
              options={choices(accounts.map((account) => account.name)).map((value) => ({ value, label: value }))}
              onChange={(value) => set("account", value)}
            />
          </FilterBar>
          <Asked look={look} asking="Asking your accounts for their regions." />
          {look.said?.asked.map(
            ({ account, problem }) =>
              problem && (
                <Callout key={account} tone="bad" title={`${account} named no regions. ${problem.message}`}>
                  {problem.fix}
                </Callout>
              ),
          )}
          {rows.length > 0 && (
            <DataTable label="Regions" columns={COLUMNS} rows={rows} rowId={(one) => `${one.account} ${one.name}`} needs="much" />
          )}
          {all.length > 0 && rows.length === 0 && (
            <Empty icon={SearchX} title="No region fits" action={<Button onClick={clear}>Clear the filters</Button>} />
          )}
        </div>
      )}
    </Page>
  );
}
