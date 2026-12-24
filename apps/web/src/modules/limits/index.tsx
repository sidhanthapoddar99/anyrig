import { PageLink } from "@/components/page-link";
import { ConfigProblem } from "@/components/config-problem";
import { type Column, DataTable } from "@/components/list/data-table";
import { Meter } from "@/components/meter";
import { Page, Part } from "@/components/page";
import { buttonLook } from "@/components/ui/button";
import type { Limit } from "@/lib/api";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { capText, leftText, SPAN, spent } from "@/lib/limits";
import { money } from "@/lib/money";
import type { PageProps } from "@/lib/page-props";

const columns = (known: boolean): Column<Limit>[] => [
  { head: "Time", cell: (limit) => SPAN[limit.span] },
  { head: "Cap", number: true, cell: (limit) => capText(limit, known) },
  {
    head: "Used",
    number: true,
    cell: (limit) => (
      <>
        {spent(limit.used, limit.at_least)}
        {limit.cap !== null && (
          <span className="mt-1.5 ml-auto block w-28 max-w-full max-sm:ml-0">
            <Meter limit={limit} />
          </span>
        )}
      </>
    ),
  },
  { head: "Set aside", number: true, cell: (limit) => money(limit.reserved) },
  { head: "Left", number: true, cell: (limit) => leftText(limit, known) },
];

function Rows({ label, limits }: { label: string; limits: Limit[] }) {
  const known = useConfigProblems().length === 0;
  return <DataTable label={label} columns={columns(known)} rows={limits} rowId={(limit) => limit.span} even />;
}

/** Each cap, and what is taken of it. */
export function Limits({ page }: PageProps) {
  const { limits } = useSnapshot();
  const accounts = [...new Set(limits.flatMap((limit) => limit.account ?? []))];
  return (
    <Page title={page.title} question={page.question} width="overview">
      <ConfigProblem />
      <Part
        title="All accounts together"
        side={
          <PageLink to="/settings/limits" className={buttonLook()}>
            Change the caps
          </PageLink>
        }
      >
        <Rows label="Caps for all accounts" limits={limits.filter((limit) => limit.account === null)} />
      </Part>
      {accounts.map((account) => (
        <Part key={account} title={account}>
          <Rows label={`Caps for ${account}`} limits={limits.filter((limit) => limit.account === account)} />
        </Part>
      ))}
      <div className="text-fg-2">
        <p>The first part of a bar is what is spent. The paler part after it is what is set aside.</p>
        <p>A day is the last 24 hours, not the time since midnight. A month begins on its first day.</p>
        <p>
          Set aside is what the open servers can still cost until they end. A new server has to fit into what is left under
          every cap. The caps of one account stand in config.toml.
        </p>
      </div>
    </Page>
  );
}
