import { PageLink } from "@/components/page-link";
import { ConfigProblem } from "@/components/config-problem";
import { type Column, DataTable } from "@/components/list/data-table";
import { Meter, MeterKey } from "@/components/meter";
import { Page, Part } from "@/components/page";
import { buttonLook } from "@/components/ui/button";
import type { Limit } from "@/lib/api";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { capText, leftText, SPAN, spent } from "@/lib/limits";
import type { PageProps } from "@/lib/page-props";
import { UnitCaps } from "./unit-caps";

const columns = (known: boolean): Column<Limit>[] => [
  {
    head: "Time",
    cell: (limit) => (
      <>
        {SPAN[limit.span]}
        <div className="mt-1.5 max-w-60">
          <Meter limit={limit} />
        </div>
      </>
    ),
  },
  { head: "Cap", number: true, cell: (limit) => capText(limit, known) },
  {
    head: "Spent",
    number: true,
    cell: (limit) => (
      <>
        <MeterKey limit={limit} part="used" />
        {spent(limit.used, limit.at_least)}
      </>
    ),
  },
  {
    head: "Set aside",
    number: true,
    cell: (limit) => (
      <>
        <MeterKey limit={limit} part="reserved" />
        {spent(limit.reserved, limit.at_least)}
      </>
    ),
  },
  { head: "Left", number: true, cell: (limit) => leftText(limit, known) },
];

function Rows({ label, limits }: { label: string; limits: Limit[] }) {
  const known = useConfigProblems().length === 0;
  return <DataTable label={label} columns={columns(known)} rows={limits} rowId={(limit) => limit.span} even />;
}

/** Each cap, and what is taken of it. */
export function Limits({ page }: PageProps) {
  const { limits, units, project } = useSnapshot();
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
        <Rows label="Caps for all accounts" limits={limits.filter((limit) => limit.account === null && limit.project === null)} />
      </Part>
      {accounts.map((account) => (
        <Part key={account} title={account}>
          <Rows label={`Caps for ${account}`} limits={limits.filter((limit) => limit.account === account)} />
        </Part>
      ))}
      {units.length > 0 && <UnitCaps units={units} />}
      {project && project.day !== null && (
        <Part title={`Project ${project.name}`}>
          <Rows label={`Cap for project ${project.name}`} limits={limits.filter((limit) => limit.project !== null)} />
          <p className="text-fg-2 wrap-anywhere">
            From {project.file}. It counts the servers of this project in all accounts.
          </p>
        </Part>
      )}
      <div className="text-fg-2">
        <p>A day is the last 24 hours, not the time since midnight. A month begins on its first day.</p>
        <p>
          Set aside is what the open servers can still cost until they end. A new server has to fit into what is left under
          every cap. The caps of one account stand in config.toml.
        </p>
      </div>
    </Page>
  );
}
