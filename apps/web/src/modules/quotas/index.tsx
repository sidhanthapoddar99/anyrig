import { Gauge } from "lucide-react";
import { Asked } from "@/components/asked";
import { Badge } from "@/components/badge";
import { ConfigProblem } from "@/components/config-problem";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { Page } from "@/components/page";
import { UnknownAccounts } from "@/components/unknown-accounts";
import { listQuotas, type Quota } from "@/lib/api";
import { useLook } from "@/lib/hooks/use-look";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { CAPACITIES } from "@/lib/start-fields";

/** How much each provider lets an account have at once, the fullest first. */
export function Quotas({ page }: PageProps) {
  const { accounts } = useSnapshot();
  const look = useLook(["quotas"], listQuotas, accounts.length > 0);
  const { said } = look;
  return (
    <Page title={page.title} question={page.question}>
      <ConfigProblem />
      <div className="flex flex-col gap-3">
        <p className="text-fg-2">
          This is for the own region of each account. anyrig never asks a provider for more by itself.
        </p>
        {accounts.length > 0 && <Asked look={look} asking="Asking your accounts for their quotas." />}
      </div>
      {accounts.length === 0 && (
        <Empty icon={Gauge} title="Nobody was asked">
          No account is known here, and each one has its own quotas.
        </Empty>
      )}
      {said && <UnknownAccounts asked={said.asked} what="quotas" />}
      {said &&
        (said.quotas.length > 0 ? (
          <DataTable
            label="Quotas"
            columns={COLUMNS}
            rows={said.quotas}
            rowId={(one) => `${one.account} ${one.region} ${one.capacity ?? "all"} ${one.name}`}
            needs="much"
          />
        ) : (
          <Empty icon={Gauge} title="No quota was seen" />
        ))}
    </Page>
  );
}

const COLUMNS: Column<Quota>[] = [
  {
    head: "What",
    cell: (one) => (
      <>
        {one.name}
        {one.capacity && <span className="block text-xs text-fg-2">{CAPACITIES[one.capacity]}</span>}
      </>
    ),
  },
  { head: "In use", number: true, cell: (one) => one.used_says },
  { head: "Allowed", number: true, cell: (one) => one.allowed_says },
  {
    head: "Used",
    cell: (one) => {
      if (one.percent === null) return "not known";
      return one.is_close ? <Badge tone="warn">{one.percent}%, close</Badge> : `${one.percent}%`;
    },
  },
  {
    head: "Account",
    cell: (one) => (
      <>
        {one.account}
        <span className="block text-xs text-fg-2">{one.region}</span>
      </>
    ),
  },
  { head: "Ask for more", cell: (one) => <More how={one.more} /> },
];

/** The provider's own page. What it gives that is no address stands as text, and never as a link. */
function More({ how }: { how: string | null }) {
  if (how === null) return "in the provider's console";
  if (!how.startsWith("https://")) return how;
  return (
    <a href={how} target="_blank" rel="noreferrer" className="underline underline-offset-2">
      The provider's page
    </a>
  );
}
