import { Callout } from "@/components/callout";
import { type Column, DataTable } from "@/components/list/data-table";
import { Moment } from "@/components/moment";
import { RowLink } from "@/components/list/row-link";
import { Part } from "@/components/page";
import type { Comparison } from "@/lib/api";
import { money } from "@/lib/money";
import { net, signed } from "@/lib/net";

type ThingBill = Comparison["things"][number];

const THINGS: Column<ThingBill>[] = [
  { head: "Name", cell: ({ id, kind, name }) => (kind === "server" ? <RowLink to={`/server/${id}`}>{name}</RowLink> : name) },
  { head: "What", cell: ({ kind }) => kind },
  { head: "Counted", number: true, cell: ({ counted }) => (counted === null ? "not known" : money(counted)) },
  { head: "Billed", number: true, cell: ({ billed }) => (billed === null ? "no line" : money(billed)) },
];

/** Whether its sentence is only the problem, which stands above for all accounts. */
const isTold = ({ says, problem }: Comparison) => says === problem?.message;

/** Whether there is anything to say about an account beside its problem. */
export const hasMore = (one: Comparison) => !isTold(one) || one.gaps.length > 0 || one.things.length > 0;

/** Where the difference of one account comes from, in the service's own sentences. */
export const AccountBill = ({ one }: { one: Comparison }) => (
  <Part title={one.account}>
    {!isTold(one) && <p className="text-fg-2">{one.says}</p>}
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
    {one.things.length > 0 && (
      <details>
        <summary className="cursor-pointer text-fg-2">Show each server and what is kept</summary>
        <div className="mt-2">
          <DataTable label={`Billed on ${one.account}`} columns={THINGS} rows={one.things} rowId={({ id }) => id} needs="little" />
        </div>
      </details>
    )}
  </Part>
);

/** What stands on the bill beside what anyrig made, and how far the provider had counted. */
const Beside = ({ one }: { one: Comparison }) => (
  <div className="text-fg-2">
    {one.not_told !== null && one.not_told > 0 && (
      <p>
        Not explained, no tag: {money(one.not_told)}. Storage and traffic without a tag of anyrig. The bill does not say whose it is. It is in no
        other number.
      </p>
    )}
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
