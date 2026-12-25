import { Badge } from "@/components/badge";
import { Card } from "@/components/card";
import { Hours } from "@/components/chart/hours";
import { Facts } from "@/components/facts";
import { type Column, DataTable } from "@/components/list/data-table";
import { Looked } from "@/components/looked";
import { Moment } from "@/components/moment";
import { Part } from "@/components/page";
import type { Server, ServerUse } from "@/lib/api";
import { useServersUse } from "@/lib/hooks/use-kept";
import { length } from "@/lib/time";
import { saysOfUse, type Slot, slots, VALUES } from "@/lib/use-state";

/** How busy a server is, and what it did in the last 24 hours. */
export function UseOfServer({ server: { id, open, mine, has_ssh } }: { server: Server }) {
  const look = useServersUse(id);
  const one = look.said?.servers.find((its) => its.server === id);
  return (
    <>
      <Part title="Use" side={one && open && <Badge tone={saysOfUse(one).tone}>{saysOfUse(one).word}</Badge>}>
        {/* No look leads to one of another computer, or to one that only its provider reaches. */}
        {open && mine && has_ssh && <Looked look={look} act="Look now" asking={look.said ? "Looking at the server." : "Reading what was seen."} />}
        {one && <Now one={one} open={open} />}
      </Part>
      {one && look.said && one.hours.length > 0 && (
        <Part title="The last 24 hours">
          <LastDay slots={slots(one.hours, look.said.read_at)} />
        </Part>
      )}
    </>
  );
}

function Now({ one, open }: { one: ServerUse; open: boolean }) {
  const { words, idle_in_all: all } = one;
  const { more } = saysOfUse(one);
  return (
    <>
      {more && <p className="text-fg-2">{more}</p>}
      <Facts
        facts={[
          ["CPU", open ? words.cpu : null],
          ["Memory", open ? words.memory : null],
          ["Disk", open ? words.disk : null],
          ["GPU", open ? words.gpu : null],
          ["Network", open ? words.network : null],
          ["Looked", open ? words.looked : null],
          [
            "No answer since",
            open && one.silent_since ? (
              <span key="silent">
                <Moment at={one.silent_since} />. {one.silent_why}
              </span>
            ) : null,
          ],
          ["Idle now", one.idle_cost_words && `It cost ${one.idle_cost_words} meanwhile`],
          ["Idle in all", all ? `${length(all.seconds * 1000)}, for ${all.cost_words ?? "a cost that is not known"}` : null],
        ]}
      />
      {one.not_known.map((what) => (
        <p key={what} className="text-fg-2">
          {what}
        </p>
      ))}
    </>
  );
}

const COLUMNS: Column<Slot>[] = [
  { head: "Hour", cell: ({ at }) => <Moment at={at} /> },
  ...VALUES.map(({ title, says }): Column<Slot> => ({ head: title, number: true, cell: says })),
  { head: "Idle", number: true, cell: ({ use }) => (use ? length(use.idle_seconds * 1000) : "not known") },
  { head: "Seen", number: true, cell: ({ use }) => length((use?.seconds_seen ?? 0) * 1000) },
];

/** The same hours as bars and as numbers. A value that nobody ever saw, such as the GPU of a server without one, has no bars. */
const LastDay = ({ slots: hours }: { slots: Slot[] }) => (
  <>
    <Card className="flex flex-col gap-6">
      {VALUES.filter(({ of }) => hours.some((slot) => of(slot) !== null)).map((value) => (
        <Hours key={value.title} value={value} slots={hours} />
      ))}
    </Card>
    <p className="text-fg-2">The mean of each hour. A dashed line is an hour that nobody saw.</p>
    <details>
      <summary className="cursor-pointer text-fg-2">As numbers</summary>
      <div className="mt-3">
        <DataTable label="Use of each hour" columns={COLUMNS} rows={hours.toReversed()} rowId={(slot) => slot.at} />
      </div>
    </details>
  </>
);
