import { BookmarkCheck } from "lucide-react";
import { Asked } from "@/components/asked";
import { Badge } from "@/components/badge";
import { ConfigProblem } from "@/components/config-problem";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { Page } from "@/components/page";
import { UnknownAccounts } from "@/components/unknown-accounts";
import { listReserved, type ReservedOne } from "@/lib/api";
import { useLook } from "@/lib/hooks/use-look";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";

/** What the accounts have paid for already. Only for looking: nothing is bought, changed or ended here. */
export function Reserved({ page }: PageProps) {
  const { accounts } = useSnapshot();
  const look = useLook(["reserved"], listReserved, accounts.length > 0);
  const { said } = look;
  const isAllKnown = said?.asked.every((one) => one.problem === null) ?? false;
  return (
    <Page title={page.title} question={page.question}>
      <ConfigProblem />
      <div className="flex flex-col gap-3">
        <p className="text-fg-2">
          anyrig only looks at this, and never buys, changes or ends any. The caps count the full price of every server
          all the same.
        </p>
        {accounts.length > 0 && <Asked look={look} asking="Asking your accounts what they have reserved." />}
      </div>
      {accounts.length === 0 && (
        <Empty icon={BookmarkCheck} title="Nobody was asked">
          No account is known here, so there is none to look into.
        </Empty>
      )}
      {said && <UnknownAccounts asked={said.asked} what="reservations" />}
      {said &&
        (said.reserved.length > 0 ? (
          <DataTable
            label="Reserved"
            columns={COLUMNS}
            rows={said.reserved}
            rowId={(one) => `${one.account} ${one.id}`}
            needs="much"
          />
        ) : (
          <Empty icon={BookmarkCheck} title={isAllKnown ? "No account has reserved anything" : "Nothing was seen"} />
        ))}
    </Page>
  );
}

const COLUMNS: Column<ReservedOne>[] = [
  {
    head: "What",
    cell: (one) => (
      <>
        {one.kind}
        <span className="block text-xs text-fg-2">{one.id}</span>
      </>
    ),
  },
  { head: "Type", cell: (one) => one.server_type ?? "any" },
  { head: "Count", number: true, cell: (one) => one.count ?? "not known" },
  {
    head: "Free",
    cell: (one) => {
      if (one.free === null) return "not known";
      return one.is_wasted ? <Badge tone="warn">{one.free}, billed unused</Badge> : one.free;
    },
  },
  { head: "Price", number: true, cell: (one) => one.price },
  { head: "Ends", cell: (one) => one.ends_says },
  {
    head: "Account",
    cell: (one) => (
      <>
        {one.account}
        <span className="block text-xs text-fg-2">{one.region ?? "every region"}</span>
      </>
    ),
  },
];
