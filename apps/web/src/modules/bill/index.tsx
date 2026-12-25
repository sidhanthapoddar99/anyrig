import { ReceiptText } from "lucide-react";
import { useState } from "react";
import { AccountTroubles } from "@/components/account-troubles";
import { ConfigProblem } from "@/components/config-problem";
import { Empty } from "@/components/empty";
import { MonthSelect } from "@/components/month-select";
import { Page, Part } from "@/components/page";
import { readBills } from "@/lib/api";
import { useKeptLook } from "@/lib/hooks/use-kept-look";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { AccountBill, hasMore } from "./components/account-bill";
import { AskBill } from "./components/ask-bill";
import { BillTable } from "./components/bill-table";

/** The provider's bill beside anyrig's own count, and a name for every difference. */
export function Bill({ page }: PageProps) {
  const { accounts } = useSnapshot();
  const [month, setMonth] = useState("");
  const look = useKeptLook(
    ["bills", month],
    (signal) => readBills(month, "kept", 0, signal),
    (kept) => readBills(month, "again", kept?.next_question ?? 0),
  );
  return (
    <Page title={page.title} question={page.question} side={<MonthSelect value={month} onChange={setMonth} />}>
      <ConfigProblem />
      {accounts.length === 0 ? (
        <Empty icon={ReceiptText} title="There is no bill to read">
          No account is known here, so no provider can tell one.
        </Empty>
      ) : (
        <AskBill look={look} />
      )}
      {look.said && look.said.accounts.length > 0 && (
        <>
          <Part title={look.said.title}>
            <BillTable accounts={look.said.accounts} />
          </Part>
          <AccountTroubles
            head="No answer about the bill"
            troubles={look.said.accounts.flatMap(({ account, problem }) => (problem ? [[account, problem]] : []))}
          />
          {look.said.accounts.filter(hasMore).map((one) => (
            <AccountBill key={one.account} one={one} />
          ))}
        </>
      )}
    </Page>
  );
}
