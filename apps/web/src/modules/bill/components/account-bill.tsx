import { Callout } from "@/components/callout";
import { type Column, DataTable } from "@/components/list/data-table";
import { Moment } from "@/components/moment";
import { RowLink } from "@/components/list/row-link";
import { Part } from "@/components/page";
import type { Comparison } from "@/lib/api";
import { money } from "@/lib/money";
import { net, signed } from "@/lib/net";

type ServerBill = Comparison["servers"][number];

const SERVERS: Column<ServerBill>[] = [
  { head: "Server", cell: ({ id, name }) => <RowLink to={`/server/${id}`}>{name}</RowLink> },
  { head: "Counted", number: true, cell: ({ counted }) => (counted === null ? "not known" : money(counted)) },
  { head: "Billed", number: true, cell: ({ billed }) => (billed === null ? "no line" : money(billed)) },
];

/** Where the difference of one account comes from, in the service's own sentences. */
export const AccountBill = ({ one }: { one: Comparison }) => (
  <Part title={one.account}>
    <p className="text-fg-2">{one.says}</p>
    {one.problem && (
      <Callout tone="bad" title={one.problem.message}>
        {one.problem.fix}
      </Callout>
    )}
    {one.fix && !one.problem && <Callout tone="warn" title={one.fix} />}
    {one.gaps.length > 0 && (
      <dl className="flex flex-col gap-2">
        {one.gaps.map((gap) => (
          <div key={gap.name} className="grid gap-x-4 sm:grid-cols-[6rem_1fr]">
            <dt className="whitespace-nowrap tabular-nums">{signed(gap.amount)}</dt>
            <dd>
              {gap.title}
              <span className="block text-fg-2">{gap.says}</span>
            </dd>
          </div>
        ))}
      </dl>
    )}
    <Beside one={one} />
    {one.servers.length > 0 && (
      <details>
        <summary className="cursor-pointer text-fg-2">Show the servers</summary>
        <div className="mt-2">
          <DataTable label={`Servers of ${one.account}`} columns={SERVERS} rows={one.servers} rowId={({ id }) => id} needs="little" />
        </div>
      </details>
    )}
  </Part>
);

/** What stands on the bill beside anyrig's servers, and how far the provider had counted. */
const Beside = ({ one }: { one: Comparison }) => (
  <div className="text-fg-2">
    {one.not_ours !== null && one.not_ours > 0 && (
      <p>{money(one.not_ours)} on this bill is for things that anyrig did not start here. It is in no other number.</p>
    )}
    {one.whole && <p>The bill of the whole account: {net(one.whole)}</p>}
    {one.read_at && (
      <p>
        The provider said so <Moment at={one.read_at} />
        {one.counted_until && (
          <>
            , and had counted until <Moment at={one.counted_until} />
          </>
        )}
        . Its month is cut in {one.zone}.
      </p>
    )}
  </div>
);
