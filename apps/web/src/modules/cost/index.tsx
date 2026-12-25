import { Card, NumberCard } from "@/components/card";
import { Days } from "@/components/chart/days";
import { type Column, DataTable } from "@/components/list/data-table";
import { Page, Part } from "@/components/page";
import type { Share, Spending } from "@/lib/api";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { hourly, spent } from "@/lib/limits";
import { money } from "@/lib/money";
import type { PageProps } from "@/lib/page-props";
import { dayName, length } from "@/lib/time";

const DAYS: Column<Spending["days"][number]>[] = [
  { head: "Day", cell: (day) => dayName(day.date) },
  { head: "Cost", number: true, cell: (day) => money(day.cost) },
];

/** What was spent, by day, by account and by project. Its days are calendar days, so no cap stands here. */
export function Cost({ page }: PageProps) {
  const { spending } = useSnapshot();
  return (
    <Page title={page.title} question={page.question} width="overview">
      <div className="grid gap-3 @lg:grid-cols-3">
        <NumberCard label="Today" number={spent(spending.today, spending.at_least)}>
          Since midnight, {spending.zone}
        </NumberCard>
        <NumberCard label="This month" number={spent(spending.month, spending.at_least)}>
          Since the first of the month
        </NumberCard>
        <NumberCard label="Per hour now" number={hourly(spending)}>
          All open servers together
        </NumberCard>
      </div>
      {spending.at_least && (
        <p className="text-fg-2">The cost of a server or of something kept cannot be told. The numbers here are the least it can be.</p>
      )}
      <Part title="The last 30 days">
        <Card>
          <Days days={spending.days} />
        </Card>
        <details>
          <summary className="cursor-pointer text-fg-2">Show the days as a table</summary>
          <div className="mt-2">
            <DataTable label="Cost of each day" columns={DAYS} rows={spending.days.toReversed()} rowId={(day) => day.date} needs="little" />
          </div>
        </details>
      </Part>
      <Part title="By account, this month">
        <Shares head="Account" shares={spending.by_account} />
      </Part>
      <Part title="By project, this month">
        <Shares head="Project" shares={spending.by_project} />
      </Part>
      <p className="text-fg-2">This is anyrig's own count, from the price per hour. The provider's bill can differ.</p>
    </Page>
  );
}

function Shares({ head, shares }: { head: string; shares: Share[] }) {
  if (shares.length === 0) return <p className="text-fg-2">Nothing ran this month.</p>;
  const most = Math.max(...shares.map((share) => share.cost), 1);
  const columns: Column<Share>[] = [
    { head, cell: (share) => share.name || "No project" },
    { head: "Servers", number: true, cell: (share) => share.servers },
    { head: "Time", number: true, cell: (share) => length(share.seconds * 1000) },
    {
      head: "Cost",
      number: true,
      cell: (share) => (
        <>
          {money(share.cost)}
          <span className="mt-1 ml-auto flex h-1 w-28 justify-end stacked:ml-0 stacked:justify-start" aria-hidden>
            <span className="rounded-full bg-chart" style={{ width: `${(share.cost / most) * 100}%` }} />
          </span>
        </>
      ),
    },
  ];
  return <DataTable label={`Cost by ${head.toLowerCase()}`} columns={columns} rows={shares} rowId={(share) => share.name} needs="little" />;
}
