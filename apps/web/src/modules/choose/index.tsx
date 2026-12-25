import { Compass } from "lucide-react";
import { Asked } from "@/components/asked";
import { ConfigProblem } from "@/components/config-problem";
import { Empty } from "@/components/empty";
import { Filter, FilterBar, Find } from "@/components/list/filters";
import { Page } from "@/components/page";
import { chooseMachine, type JobSearch } from "@/lib/api";
import { choices } from "@/lib/filter";
import { useFilters } from "@/lib/hooks/use-filters";
import { useLook } from "@/lib/hooks/use-look";
import { useSettled } from "@/lib/hooks/use-settled";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { isNeed, NEED } from "@/lib/looks";
import type { PageProps } from "@/lib/page-props";
import { Choice } from "./choice";

/** What can be chosen besides on demand. */
const PAID = [
  { value: "spot", label: "spot" },
  { value: "any", label: "whichever is cheaper" },
];

const paid = (value: string | undefined): JobSearch["capacity"] =>
  value === "spot" || value === "any" ? value : "on-demand";

/** Where a job should run, over all accounts. What it needs stands in the address, so a link says the same. */
export function Choose({ page }: PageProps) {
  const { accounts } = useSnapshot();
  const { filters, set, clear } = useFilters();
  const field = (name: string) => (filters[name] ?? "").trim();
  const typed = [field("need"), field("time"), field("region"), field("traffic")].join("\n");
  const settled = useSettled(typed);
  const [need = "", time = "", region = "", traffic = ""] = settled.split("\n");
  const capacity = paid(filters.paid);
  // Without a choice every account counts here. A start still asks for a yes to the one that pays.
  const account = filters.account ?? "any";
  const search: JobSearch = {
    ...(isNeed(need) ? { need } : { server_type: need }),
    time,
    region,
    traffic_out: traffic,
    capacity,
    account,
  };
  const look = useLook(
    ["choose", settled, capacity ?? "", account],
    (signal, refresh) => chooseMachine({ ...search, refresh }, signal),
    need !== "" && accounts.length > 0,
  );
  const isWhole = settled === typed;
  // The choice for another job would look like the answer to this one.
  const said = isWhole && need !== "" && !look.asks && !look.wrong ? look.said : null;
  return (
    <Page title={page.title} question={page.question}>
      <ConfigProblem />
      <div className="flex flex-col gap-4">
        <p className="text-fg-2">
          Write what the job needs, such as <code className="font-mono text-xs">{NEED}</code>, or the name of a type.
          The credits that expire soonest come first, then the lowest price. This only looks.
        </p>
        <FilterBar active={Object.values(filters).some((value) => value !== undefined)} onClear={clear}>
          <Find what="Need or type" value={filters.need} onChange={(value) => set("need", value)} />
          <Find what="Time, such as 4h" value={filters.time} onChange={(value) => set("time", value)} />
          <Find what="Region, or any" value={filters.region} onChange={(value) => set("region", value)} />
          <Find what="Traffic out, such as 100G" value={filters.traffic} onChange={(value) => set("traffic", value)} />
          <Filter name="Paid" value={filters.paid} options={PAID} onChange={(value) => set("paid", value)} />
          <Filter
            name="Account"
            value={filters.account}
            options={choices(accounts.map((one) => one.name)).map((value) => ({ value, label: value }))}
            onChange={(value) => set("account", value)}
          />
        </FilterBar>
        {need === "" || accounts.length === 0 ? (
          <Empty icon={Compass} title={accounts.length === 0 ? "No account is known here" : "What does the job need?"} />
        ) : (
          <Asked look={look} asking="Asking your accounts what they can rent." />
        )}
        {said && <Choice chosen={said} job={{ time, traffic_out: traffic }} />}
      </div>
    </Page>
  );
}
