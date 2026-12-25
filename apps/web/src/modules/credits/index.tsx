import { Coins } from "lucide-react";
import { useQueryClient } from "@tanstack/react-query";
import { AccountTroubles } from "@/components/account-troubles";
import { Asked } from "@/components/asked";
import { Callout } from "@/components/callout";
import { ConfigProblem } from "@/components/config-problem";
import { Empty } from "@/components/empty";
import { Page, Part } from "@/components/page";
import { type Credits as Said, readCredits } from "@/lib/api";
import { useKeptLook } from "@/lib/hooks/use-kept-look";
import type { PageProps } from "@/lib/page-props";
import { AddCredit } from "./components/add-credit";
import { CreditTable } from "./components/credit-table";

const LOOK = ["credits"];

/** What each account has left and until when. Asking for it is free, so the page asks when its answer is old. */
export function CreditsPage({ page }: PageProps) {
  const client = useQueryClient();
  const look = useKeptLook(
    LOOK,
    (signal) => readCredits("if-old", signal),
    () => readCredits("again"),
  );
  // A changed credit is on the list at once, and no provider is asked for that.
  const changed = async () => client.setQueryData(["look", ...LOOK], await readCredits("kept"));
  return (
    <Page title={page.title} question={page.question}>
      <ConfigProblem />
      <div className="flex flex-col gap-3">
        <p className="text-fg-2">
          A credit opens no room under a cap: what a server costs counts there also when a credit pays for it.
        </p>
        <Asked look={look} asking="Asking your accounts what they have left." />
      </div>
      {look.said && <Known said={look.said} onChanged={changed} />}
      <AddCredit onChanged={changed} />
    </Page>
  );
}

function Known({ said, onChanged }: { said: Said; onChanged: () => void }) {
  const rows = said.accounts.flatMap(({ account, credits }) => credits.map((one) => ({ ...one, account })));
  return (
    <>
      {said.warnings.map((warning) => (
        <Callout key={warning} tone="warn" title={warning} />
      ))}
      <Part title="Credits">
        {rows.length > 0 ? (
          <CreditTable rows={rows} onChanged={onChanged} />
        ) : (
          <Empty icon={Coins} title="No credit is known">
            Type one in below when its provider does not tell it.
          </Empty>
        )}
        {said.accounts.map(({ account, says }) => says && (
          <p key={account} className="text-fg-2">
            {account}: {says}
          </p>
        ))}
        <AccountTroubles
          head="No answer about credit"
          troubles={said.accounts.flatMap(({ account, problem }) => (problem ? [[account, problem]] : []))}
        />
      </Part>
    </>
  );
}
