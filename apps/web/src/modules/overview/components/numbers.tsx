import type { ReactNode } from "react";
import { NumberCard } from "@/components/card";
import { Meter, MeterKey } from "@/components/meter";
import type { Limit } from "@/lib/api";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { hourly, leftText, limitOf, SPAN, spent } from "@/lib/limits";
import { price } from "@/lib/money";

/** The four numbers of the first page. */
export function Numbers() {
  const { open_servers, spending, limits } = useSnapshot();
  const known = useConfigProblems().length === 0;
  const day = limitOf(limits, null, "day");
  const month = limitOf(limits, null, "month");
  return (
    <div className="grid gap-3 @xs:grid-cols-2 @2xl:grid-cols-4">
      <NumberCard label="Open servers" number={String(open_servers)} to="/servers/running">
        {hourly(spending)} an hour together
      </NumberCard>
      {day && <CapCard limit={day} known={known} />}
      {month && <CapCard limit={month} known={known} />}
      <NumberCard label="Set aside" number={spent(spending.still_reserved, spending.open_at_least)} to="/spending/limits">
        What the open servers can still cost until they end
      </NumberCard>
    </div>
  );
}

/** What was spent, and under it all that is taken of the cap for the same time. */
const CapCard = ({ limit, known }: { limit: Limit; known: boolean }) => (
  <NumberCard label={SPAN[limit.span]} number={spent(limit.used, limit.at_least)} to="/spending/limits">
    {limit.cap === null ? (
      known ? "No cap is set" : "Its cap is not known"
    ) : (
      <>
        <Meter limit={limit} />
        <Line amount={spent(limit.used, limit.at_least)}>
          <MeterKey limit={limit} part="used" />
          Spent
        </Line>
        <Line amount={spent(limit.reserved, limit.at_least)}>
          <MeterKey limit={limit} part="reserved" />
          Set aside
        </Line>
        <Line amount={leftText(limit, known)}>Left of {price(limit.cap)}</Line>
      </>
    )}
  </NumberCard>
);

const Line = ({ amount, children }: { amount: string; children: ReactNode }) => (
  <p className="mt-1.5 flex flex-wrap justify-between gap-x-2">
    <span>{children}</span>
    <span className="text-fg-1 tabular-nums">{amount}</span>
  </p>
);
