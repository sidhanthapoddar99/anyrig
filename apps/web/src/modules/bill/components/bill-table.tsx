import { Badge } from "@/components/badge";
import { type Column, DataTable } from "@/components/list/data-table";
import type { Comparison } from "@/lib/api";
import { useProviderTitle } from "@/lib/hooks/use-snapshot";
import { spent } from "@/lib/limits";
import { net, signed } from "@/lib/net";
import type { Tone } from "@/lib/server-state";

const TONE: Record<Comparison["state"], Tone> = {
  compared: "good",
  "not-final": "info",
  "not-asked": "plain",
  "tag-not-on": "warn",
  cannot: "plain",
};

/** One line for each account. A bill that nobody has is a dash and never $0.00. */
export function BillTable({ accounts }: { accounts: Comparison[] }) {
  const title = useProviderTitle();
  const columns: Column<Comparison>[] = [
    {
      head: "Account",
      cell: (one) => (
        <>
          {one.account}
          <span className="block text-xs text-fg-2">{title(one.provider)}</span>
        </>
      ),
    },
    { head: "anyrig's count", number: true, cell: (one) => spent(one.counted, one.at_least) },
    { head: "The bill", number: true, cell: ({ billed }) => (billed ? net(billed) : "–") },
    { head: "Difference", number: true, cell: ({ difference }) => (difference ? signed(difference) : "–") },
    { head: "State", cell: ({ state, word }) => <Badge tone={TONE[state]}>{word}</Badge> },
  ];
  return <DataTable label="Bills" columns={columns} rows={accounts} rowId={(one) => one.account} needs="some" />;
}
