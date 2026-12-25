import { ChartLine, SearchX } from "lucide-react";
import { Asked } from "@/components/asked";
import { Callout } from "@/components/callout";
import { Line } from "@/components/chart/line";
import { ConfigProblem } from "@/components/config-problem";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { Filter, FilterBar, Find } from "@/components/list/filters";
import { Page } from "@/components/page";
import { listPrices, type PriceView } from "@/lib/api";
import { useFilters } from "@/lib/hooks/use-filters";
import { useLook } from "@/lib/hooks/use-look";
import { useSettled } from "@/lib/hooks/use-settled";
import type { PageProps } from "@/lib/page-props";
import { CAPACITIES } from "@/lib/start-fields";

const columns = (days: number): Column<PriceView>[] => [
  { head: "Region", cell: (one) => one.region },
  { head: "Now", number: true, cell: (one) => one.now_text },
  { head: "Lowest", number: true, cell: (one) => one.lowest_text },
  { head: "Highest", number: true, cell: (one) => one.highest_text },
  { head: `The last ${days} days`, cell: (one) => <Line days={one.line} what={`${one.region} at ${one.account}`} /> },
  { head: "Taken back", cell: (one) => one.taken_back },
  {
    head: "Account",
    cell: (one) => (
      <>
        {one.account}
        <span className="block text-xs text-fg-2">
          {one.source === "provider" ? "told by the provider" : "seen by anyrig"}
        </span>
      </>
    ),
  },
];

/** What one type cost over the last days. Only that one is asked for, once its name stands there. */
export function PriceHistory({ page }: PageProps) {
  const { filters, set, clear } = useFilters();
  const typed = { what: (filters.type ?? "").trim(), region: (filters.region ?? "").trim() };
  const what = useSettled(typed.what);
  const region = useSettled(typed.region);
  // Without a choice it is the Spot price, because a fixed one has hardly a past.
  const capacity = filters.paid === "on-demand" ? "on-demand" : "spot";
  const look = useLook(
    ["prices", what, region, capacity],
    (signal, refresh) => listPrices({ what, region, capacity, refresh }, signal),
    what !== "",
  );
  const said = what === "" || what !== typed.what ? null : look.said;
  const active = [filters.type, filters.region, filters.paid].some((value) => value !== undefined);
  return (
    <Page title={page.title} question={page.question}>
      <ConfigProblem />
      <div className="flex flex-col gap-4">
        <FilterBar active={active} onClear={clear}>
          <Find what="Type, such as t3.small" value={filters.type} onChange={(value) => set("type", value)} />
          <Find what="Region" value={filters.region} onChange={(value) => set("region", value)} />
          <Filter
            name="Paid"
            value={capacity}
            options={Object.entries(CAPACITIES).map(([value, label]) => ({ value, label }))}
            onChange={(value) => set("paid", value)}
          />
        </FilterBar>
        {what === "" ? (
          <Empty icon={ChartLine} title="Which type?">
            Write its whole name, as the list of machine types has it. For a machine of a market it is the model with
            the count, such as 1 × RTX 4090.
          </Empty>
        ) : (
          <Asked look={look} asking="Asking for the old prices." />
        )}
        {said?.problems.map(({ account, problem }) => (
          <Callout key={account} tone="warn" title={`${account}: ${problem.message}`}>
            {problem.fix}
          </Callout>
        ))}
        {said && said.prices.length > 0 && (
          <DataTable
            label={`Prices of ${said.what}`}
            columns={columns(said.days)}
            rows={said.prices}
            rowId={(one) => `${one.account} ${one.region}`}
            needs="much"
          />
        )}
        {said?.prices.length === 0 && <Empty icon={SearchX} title="No price is known" />}
      </div>
    </Page>
  );
}
