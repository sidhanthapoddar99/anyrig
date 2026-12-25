import { Cloud } from "lucide-react";
import { Tag } from "@/components/badge";
import { ConfigProblem } from "@/components/config-problem";
import { CopyText } from "@/components/copy-text";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { Page, Part } from "@/components/page";
import { type Account, checkAccounts, type Limit } from "@/lib/api";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useLook } from "@/lib/hooks/use-look";
import { useProviderTitle, useSnapshot } from "@/lib/hooks/use-snapshot";
import { limitOf, SPAN, spent } from "@/lib/limits";
import { price } from "@/lib/money";
import type { PageProps } from "@/lib/page-props";
import { Calls } from "./components/calls";
import { Providers } from "./components/providers";
import { Ready, State } from "./components/ready";

const LINES = `[accounts.work]
provider = "aws"
profile = "work"
region = "us-east-1"
day = 20
month = 200`;

/** What was spent of a cap, and the cap under it. */
const Spent = ({ limit }: { limit: Limit | undefined }) =>
  limit ? (
    <>
      {spent(limit.used, limit.at_least)}
      <span className="block text-xs text-fg-2">{limit.cap === null ? "no cap" : `of ${price(limit.cap)}`}</span>
    </>
  ) : (
    "not known"
  );

/** The accounts in config.toml, and how to add one. */
export function CloudAccounts({ page }: PageProps) {
  const { accounts, limits, settings } = useSnapshot();
  const look = useLook(["accounts"], checkAccounts, accounts.length > 0);
  const title = useProviderTitle();
  const columns: Column<Account>[] = [
    {
      head: "Name",
      cell: (account) => (
        <span className="flex flex-wrap items-center gap-2">
          {account.name}
          {account.default && <Tag>Default</Tag>}
        </span>
      ),
    },
    { head: "State", cell: (account) => <State account={account.name} look={look} /> },
    {
      head: "Provider",
      cell: (account) => (
        <>
          {title(account.provider)}
          <span className="block text-xs text-fg-2">Profile {account.profile}</span>
        </>
      ),
    },
    { head: "Region", cell: (account) => account.region ?? "the provider's own" },
    { head: "Open servers", number: true, cell: (account) => account.open_servers },
    { head: SPAN.day, number: true, cell: (account) => <Spent limit={limitOf(limits, account.name, "day")} /> },
    { head: SPAN.month, number: true, cell: (account) => <Spent limit={limitOf(limits, account.name, "month")} /> },
  ];
  const unknown = useConfigProblems().length > 0;
  return (
    <Page title={page.title} question={page.question} width="overview">
      <ConfigProblem />
      {unknown ? null : accounts.length > 0 ? (
        <DataTable label="Cloud accounts" columns={columns} rows={accounts} rowId={(account) => account.name} needs="much" />
      ) : (
        <Empty icon={Cloud} title="No account yet">
          Add one with the lines below, and it shows here at once.
        </Empty>
      )}
      {accounts.length > 0 && <Ready look={look} />}
      <Calls said={look.said} />
      <Part title="Add an account">
        <p className="text-fg-2">
          Put these lines into <code className="font-mono text-xs wrap-anywhere">{settings.file}</code> and change them to
          fit. The name after the dot is yours to choose. The profile is the name of the login in the provider's own tool, and
          anyrig never keeps the login itself. The region and the two caps can be left out.
        </p>
        <CopyText text={LINES} what="the lines" />
      </Part>
      <Providers />
    </Page>
  );
}
