import { NumberCard } from "@/components/card";
import { Meter } from "@/components/meter";
import type { Limit } from "@/lib/api";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { leftText, limitOf, SPAN, spent } from "@/lib/limits";
import { money, price } from "@/lib/money";

/** The four numbers of the first page. */
export function Numbers() {
  const { servers, spending, limits } = useSnapshot();
  const known = useConfigProblems().length === 0;
  const day = limitOf(limits, null, "day");
  const month = limitOf(limits, null, "month");
  return (
    <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
      <NumberCard label="Open servers" number={String(servers.filter((server) => server.open).length)} to="/servers/running">
        {price(spending.per_hour)} an hour together
      </NumberCard>
      {day && <CapCard limit={day} known={known} />}
      {month && <CapCard limit={month} known={known} />}
      <NumberCard label="Set aside" number={money(spending.still_reserved)} to="/spending/limits">
        What the open servers can still cost until they end
      </NumberCard>
    </div>
  );
}

/** What was spent, held against the cap for the same time. */
const CapCard = ({ limit, known }: { limit: Limit; known: boolean }) => (
  <NumberCard label={SPAN[limit.span]} number={spent(limit.used, limit.at_least)} to="/spending/limits">
    {limit.cap === null ? (
      known ? "No cap is set" : "Its cap is not known"
    ) : (
      <>
        <Meter label={`Used of the cap, ${SPAN[limit.span].toLowerCase()}`} used={limit.used} most={limit.cap} />
        <p className="mt-1.5">
          of {price(limit.cap)}. Left: {leftText(limit, known)}
        </p>
      </>
    )}
  </NumberCard>
);
