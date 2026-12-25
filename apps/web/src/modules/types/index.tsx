import { SearchX } from "lucide-react";
import { Asked } from "@/components/asked";
import { Callout } from "@/components/callout";
import { ConfigProblem } from "@/components/config-problem";
import { Empty } from "@/components/empty";
import { Filter, FilterBar, Find } from "@/components/list/filters";
import { Page } from "@/components/page";
import { PageLink } from "@/components/page-link";
import { Refusal } from "@/components/refusal";
import { Button, buttonLook } from "@/components/ui/button";
import { type Listing, listTypes } from "@/lib/api";
import { choices, chosen, matches } from "@/lib/filter";
import { useFilters } from "@/lib/hooks/use-filters";
import { useLook } from "@/lib/hooks/use-look";
import { useNeed } from "@/lib/hooks/use-need";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { NEED } from "@/lib/looks";
import type { PageProps } from "@/lib/page-props";
import { CAPACITIES } from "@/lib/start-fields";
import { cn, count } from "@/lib/utils";
import { TypeTable } from "./table";

/** The types of server that the accounts can have, cheapest first. */
export function Types({ page }: PageProps) {
  const { accounts } = useSnapshot();
  const { filters, set, clear } = useFilters();
  const { need, find, settled } = useNeed(filters.find ?? "");
  const look = useLook(["types", need], (signal) => listTypes({ need }, signal), accounts.length > 0);
  // What was typed is no need. The list of a moment ago does not fit it, and to ask again is no use.
  const isNoNeed = need !== "" && look.wrong?.cause === "usage";
  const said = isNoNeed ? null : look.said;
  const types = (said?.types ?? []).filter(
    (one) =>
      matches(find, [one.server_type, one.has.gpus, one.has.arch, one.region]) &&
      chosen(filters.account, one.account) &&
      chosen(filters.paid, one.capacity),
  );
  const active = [filters.find, filters.account, filters.paid].some((value) => value !== undefined);
  return (
    <Page title={page.title} question={page.question}>
      <ConfigProblem />
      {accounts.length === 0 ? (
        <NoAccount />
      ) : (
        <div className="flex flex-col gap-4">
          <p className="text-fg-2">
            Find by a name, or by what you need, such as <code className="font-mono text-xs">{NEED}</code>. A type goes into
            the form of a new server, and nothing starts there without your yes.
          </p>
          <FilterBar active={active} onClear={clear}>
            <Find what="Name or need" value={filters.find} onChange={(value) => set("find", value)} />
            <Filter
              name="Account"
              value={filters.account}
              options={choices(accounts.map((account) => account.name)).map((value) => ({ value, label: value }))}
              onChange={(value) => set("account", value)}
            />
            <Filter
              name="Paid"
              value={filters.paid}
              options={Object.entries(CAPACITIES).map(([value, label]) => ({ value, label }))}
              onChange={(value) => set("paid", value)}
            />
          </FilterBar>
          {isNoNeed ? (
            <Refusal why={look.wrong} />
          ) : (
            <Asked look={look} asking="Asking your accounts what they can rent." />
          )}
          {said && <Lists said={said} />}
          {said && types.length > 0 && (
            <div className={cn(!settled && "text-fg-2")} aria-busy={!settled || look.asks}>
              <TypeTable types={types} />
            </div>
          )}
          {said && types.length === 0 && (
            <Empty icon={SearchX} title="No type fits" action={active && <Button onClick={clear}>Clear the filters</Button>}>
              {need ? "One whose amounts nobody knows never fits a need." : undefined}
            </Empty>
          )}
        </div>
      )}
    </Page>
  );
}

const NoAccount = () => (
  <Empty
    icon={SearchX}
    title="Nobody was asked"
    action={
      <PageLink to="/accounts/cloud" className={buttonLook()}>
        See the accounts
      </PageLink>
    }
  >
    No account is known here, and each one has its own list of types and prices.
  </Empty>
);

/** How old the list of each account is, and which account has none. */
export const Lists = ({ said }: { said: Listing }) => (
  <div className="flex flex-col gap-2">
    {said.asked.map(({ account, problem, types, region, age, old }) =>
      problem ? (
        <Callout key={account} tone="bad" title={`${account} has no list. ${problem.message}`}>
          {problem.fix}
        </Callout>
      ) : (
        <div key={account} className="flex flex-col gap-2">
          <p className="text-fg-2">
            {account}: {count(types, "type")} in {region ?? "no region"}, the list is {age ?? "not known"} old
          </p>
          {old && <Callout tone="warn" title={`The list of ${account} is an old one. ${old}`} />}
        </div>
      ),
    )}
  </div>
);
