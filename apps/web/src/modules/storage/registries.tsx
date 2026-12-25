import { Container } from "lucide-react";
import { Asked } from "@/components/asked";
import { Callout } from "@/components/callout";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { Moment } from "@/components/moment";
import { Page } from "@/components/page";
import { type Registry, registries } from "@/lib/api";
import { useLook } from "@/lib/hooks/use-look";
import { useProviderTitle, useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { size } from "@/lib/size";

type Row = Registry["repositories"][number] & Pick<Registry, "account" | "provider">;

/** What the container images of the accounts take up. Only for looking. */
export function Registries({ page }: PageProps) {
  const { accounts } = useSnapshot();
  const look = useLook(["registries"], registries, accounts.length > 0);
  return (
    <Page title={page.title} question={page.question}>
      <div className="flex flex-col gap-3">
        <p className="text-fg-2">This page only looks. Delete old images with the provider's own tool.</p>
        {accounts.length > 0 && <Asked look={look} asking="Asking your accounts for their registries." />}
      </div>
      {accounts.length === 0 && (
        <Empty icon={Container} title="Nobody was asked">
          No account is known here, so there is none to look into.
        </Empty>
      )}
      {look.said && <All said={look.said} />}
    </Page>
  );
}

function All({ said }: { said: Registry[] }) {
  const title = useProviderTitle();
  const rows = said.flatMap(({ account, provider, repositories }) =>
    repositories.map((one): Row => ({ ...one, account, provider })),
  );
  const columns: Column<Row>[] = [
    { head: "Repository", cell: (one) => one.name },
    { head: "Images", number: true, cell: (one) => one.images },
    { head: "Size", number: true, cell: (one) => (one.bytes === null ? "not known" : size(one.bytes)) },
    { head: "Newest", cell: (one) => <Moment at={one.newest} /> },
    { head: "Oldest", cell: (one) => <Moment at={one.oldest} /> },
    {
      head: "Account",
      cell: (one) => (
        <>
          {one.account}
          <span className="block text-xs text-fg-2">{title(one.provider)}</span>
        </>
      ),
    },
  ];
  return (
    <>
      {said.map(({ account, problem }) =>
        problem === null ? null : (
          <Callout key={account} tone="warn" title={`${account}: ${problem.message}`}>
            {problem.fix}
          </Callout>
        ),
      )}
      {rows.length > 0 ? (
        <DataTable
          label="Repositories"
          columns={columns}
          rows={rows}
          rowId={(one) => `${one.account} ${one.name}`}
        />
      ) : (
        <Empty icon={Container} title="No container image was seen" />
      )}
    </>
  );
}
