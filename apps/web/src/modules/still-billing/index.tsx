import { HardDrive } from "lucide-react";
import { AccountTroubles } from "@/components/account-troubles";
import { Asked } from "@/components/asked";
import { Callout } from "@/components/callout";
import { NumberCard } from "@/components/card";
import { ConfigProblem } from "@/components/config-problem";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { Moment } from "@/components/moment";
import { Page } from "@/components/page";
import { readStillBilling, type StillBilling as Said, type Thing } from "@/lib/api";
import { useLook } from "@/lib/hooks/use-look";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { joined } from "@/lib/joined";
import { spent } from "@/lib/limits";
import { money, price } from "@/lib/money";
import type { PageProps } from "@/lib/page-props";

/** A price that nobody knows says so, and is never nothing. */
const known = (amount: number | null, at_most: boolean, words: (micros: number) => string) =>
  amount === null ? "not known" : `${at_most ? "at most " : ""}${words(amount)}`;

/** What tells it apart: the provider's own ID, or else that of the record here. */
const its = (one: Thing) => one.id ?? one.record ?? "ID not known";

const COLUMNS: Column<Thing>[] = [
  {
    head: "Name",
    cell: (one) => (
      <>
        {one.name ?? its(one)}
        <span className="block text-xs text-fg-2">{one.name === null ? one.kind : `${one.kind}, ${its(one)}`}</span>
      </>
    ),
  },
  { head: "Per month", number: true, cell: (one) => known(one.per_month, one.at_most, money) },
  { head: "Per hour", number: true, cell: (one) => known(one.per_hour, one.at_most, price) },
  { head: "Size", number: true, cell: (one) => joined(one.size ?? "–") },
  { head: "Since", cell: (one) => <Moment at={one.since} /> },
  { head: "Whose", cell: (one) => one.whose },
  { head: "Project", cell: (one) => one.project ?? "none" },
  {
    head: "Account",
    cell: (one) => (
      <>
        {one.account}
        <span className="block text-xs text-fg-2">{one.region}</span>
      </>
    ),
  },
  { head: "Who can end it", cell: (one) => one.says },
];

/** Disks, snapshots, addresses and other things that cost money although no server runs. Nothing ends here. */
export function StillBilling({ page }: PageProps) {
  const { accounts } = useSnapshot();
  const look = useLook(["still-billing"], readStillBilling, accounts.length > 0);
  return (
    <Page title={page.title} question={page.question}>
      <ConfigProblem />
      {accounts.length > 0 ? (
        <Asked look={look} asking="Asking your accounts what they keep." />
      ) : (
        <Empty icon={HardDrive} title="Nobody was asked">
          No account is known here, so there is none to look into.
        </Empty>
      )}
      {look.said && <Things said={look.said} />}
    </Page>
  );
}

const Things = ({ said }: { said: Said }) => (
  <>
    <div className="grid gap-3 @lg:grid-cols-3">
      <NumberCard label="Per month" number={spent(said.per_month, said.at_least)}>
        What bills by the hour counts with {"31\u00a0days"}
      </NumberCard>
      <NumberCard label="Per hour" number={said.at_least ? `at least ${price(said.per_hour)}` : price(said.per_hour)} />
      <NumberCard label="Without a known price" number={String(said.not_priced)}>
        They are in no sum
      </NumberCard>
    </div>
    {said.looked_in.length > 0 && (
      <p className="text-fg-2">Looked in {said.looked_in.join(", ")}, and in no other region there.</p>
    )}
    <AccountTroubles head="Not seen, so there may be more" troubles={said.not_seen.map(({ what, why }) => [what, why])} />
    {said.problems.map((why) => (
      <Callout key={why.message} tone="bad" title={why.message}>
        {why.fix}
      </Callout>
    ))}
    {said.things.length > 0 ? (
      <DataTable
        label="Still billing"
        columns={COLUMNS}
        rows={said.things}
        rowId={(one) => `${one.account} ${one.region} ${one.kind} ${its(one)}`}
        needs="most"
      />
    ) : (
      <Empty icon={HardDrive} title="Nothing beside servers was seen that costs money" />
    )}
  </>
);
