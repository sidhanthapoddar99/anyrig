import { Cloud } from "lucide-react";
import { Asked } from "@/components/asked";
import { Badge } from "@/components/badge";
import { Callout } from "@/components/callout";
import { ConfigProblem } from "@/components/config-problem";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { RowLink } from "@/components/list/row-link";
import { Moment } from "@/components/moment";
import { Page } from "@/components/page";
import { everything, type Held, type Holding } from "@/lib/api";
import { useLook } from "@/lib/hooks/use-look";
import { useProviderTitle, useSnapshot } from "@/lib/hooks/use-snapshot";
import { WHOSE_SAYS } from "@/lib/looks";
import type { PageProps } from "@/lib/page-props";

interface Row extends Held {
  account: string;
  provider: string;
}

/** Everything that costs money on the accounts, whoever started it. Only for looking: nothing ends here. */
export function OnTheAccounts({ page }: PageProps) {
  const { accounts } = useSnapshot();
  const look = useLook(["everything"], everything, accounts.length > 0);
  return (
    <Page title={page.title} question={page.question}>
      <ConfigProblem />
      <div className="flex flex-col gap-3">
        <p className="text-fg-2">
          This page only looks. anyrig ends what this computer started, under Running, and nothing else.
        </p>
        {accounts.length > 0 && <Asked look={look} asking="Asking your accounts what they hold." />}
      </div>
      {accounts.length === 0 && (
        <Empty icon={Cloud} title="Nobody was asked">
          No account is known here, so there is none to look into.
        </Empty>
      )}
      {look.said && <All said={look.said} />}
    </Page>
  );
}

export function All({ said }: { said: Holding[] }) {
  const { servers } = useSnapshot();
  const title = useProviderTitle();
  const rows = said.flatMap(({ account, provider, things }) => things.map((one) => ({ ...one, account, provider })));
  const columns: Column<Row>[] = [
    {
      head: "Name",
      cell: (one) => {
        const name = one.name ?? one.id;
        const its = one.whose === "ours" && servers.find((server) => server.id === one.server);
        return (
          <>
            {its ? <RowLink to={`/server/${its.id}`}>{name}</RowLink> : name}
            {one.name !== null && <span className="block text-xs text-fg-2">{one.id}</span>}
          </>
        );
      },
    },
    { head: "Whose", cell: ({ whose }) => <Badge tone={WHOSE_SAYS[whose].tone}>{WHOSE_SAYS[whose].word}</Badge> },
    // A disk has no type, and it is the only thing here that is no server.
    { head: "Type", cell: (one) => one.server_type ?? one.kind },
    { head: "State", cell: (one) => one.state },
    { head: "Started", cell: (one) => <Moment at={one.started_at} /> },
    { head: "End at its start", cell: (one) => <Moment at={one.planned_end} unknown="none named" /> },
    { head: "Project", cell: (one) => one.project ?? "none" },
    {
      head: "Account",
      cell: (one) => (
        <>
          {one.account}
          <span className="block text-xs text-fg-2">
            {title(one.provider)}, {one.region}
          </span>
        </>
      ),
    },
  ];
  const seen = new Set(rows.map((one) => one.whose));
  return (
    <>
      <Where said={said} />
      {rows.length > 0 ? (
        <DataTable
          label="On the accounts"
          columns={columns}
          rows={rows}
          rowId={(one) => `${one.account} ${one.region} ${one.id}`}
          needs="much"
        />
      ) : (
        <Empty icon={Cloud} title="Nothing that costs money was seen" />
      )}
      <dl className="flex flex-col gap-2 text-fg-2">
        {Object.entries(WHOSE_SAYS).map(
          ([whose, { word, means }]) =>
            seen.has(whose as Held["whose"]) && (
              <div key={whose} className="grid gap-x-4 sm:grid-cols-[9rem_1fr]">
                <dt className="text-fg-1">{word}</dt>
                <dd>{means}</dd>
              </div>
            ),
        )}
      </dl>
    </>
  );
}

/** Where each account was looked into, because what stands elsewhere is not seen. */
const Where = ({ said }: { said: Holding[] }) => (
  <div className="flex flex-col gap-3">
    {said.map(({ account, problem, regions, unseen }) =>
      problem === null ? null : (
        <Callout
          key={account}
          tone="bad"
          title={`${regions.length > 0 ? `${unseen.join(" and ")} of ${account}` : account} was not seen. ${problem.message}`}
        >
          {problem.fix}
        </Callout>
      ),
    )}
    {said.map(
      ({ account, old }) =>
        old && <Callout key={account} tone="warn" title={`The list of ${account} is an old one. ${old}`} />,
    )}
    {said.map(({ account, regions }) =>
      regions.length > 0 ? (
        <p key={account} className="text-fg-2">
          {account}: looked in {regions.join(", ")}
        </p>
      ) : null,
    )}
  </div>
);
