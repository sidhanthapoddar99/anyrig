import { useQuery } from "@tanstack/react-query";
import { Timer } from "lucide-react";
import { useState } from "react";
import { EndingWhole } from "@/components/act/ending-whole";
import { Badge } from "@/components/badge";
import { CopyText } from "@/components/copy-text";
import { Empty } from "@/components/empty";
import { Facts } from "@/components/facts";
import { type Column, DataTable } from "@/components/list/data-table";
import { Distance } from "@/components/moment";
import { Page } from "@/components/page";
import { Refusal } from "@/components/refusal";
import { Button } from "@/components/ui/button";
import { Question } from "@/components/ui/question";
import { UnreadList } from "@/components/unread-list";
import { asServiceError, listPools, type Pool, type PoolPlan, quotePool, turnPoolOff, turnPoolOn } from "@/lib/api";
import { useFleets, useFleetsChange } from "@/lib/hooks/use-fleets";
import { PAID, poolSays, servers } from "@/lib/fleets-state";
import { money, price } from "@/lib/money";
import type { PageProps } from "@/lib/page-props";
import { count } from "@/lib/utils";

const POOL = `[pools.ci]
type = "c7i.2xlarge"
day = 10`;

/** The pools of the config, and what they keep ready. */
export function Pools({ page }: PageProps) {
  const { said, wrong } = useFleets(["pools"], listPools);
  return (
    <Page title={page.title} question={page.question}>
      <p className="text-fg-2">
        Servers that wait cost money as long as they wait. The background service fills a pool up again.
      </p>
      <UnreadList wrong={wrong} problems={said?.problems} />
      {said && <All pools={said.pools} />}
    </Page>
  );
}

const COLUMNS: Column<Pool>[] = [
  {
    head: "Pool",
    cell: (one) => (
      <>
        {one.name}
        <span className="block text-xs text-fg-2">{one.server_type ?? "chosen by its need"}</span>
      </>
    ),
  },
  {
    head: "State",
    cell: (one) => (
      <>
        <Badge tone={poolSays(one).tone}>{poolSays(one).word}</Badge>
        {one.why && <span className="mt-1 block text-xs text-fg-2">{one.why}</span>}
      </>
    ),
  },
  { head: "Ready", number: true, cell: (one) => `${one.ready} of ${one.wanted}` },
  { head: "In use", number: true, cell: (one) => one.in_use },
  { head: "Idle limit", number: true, cell: (one) => one.idle },
  { head: "Cost per hour", number: true, cell: (one) => price(one.price_per_hour) },
  {
    head: "Last 24 hours",
    number: true,
    cell: (one) => (
      <>
        {one.state === "off" ? "none" : one.spent === null ? "not known" : money(one.spent)}
        <span className="block text-xs text-fg-2">of at most {one.day === null ? "no limit named" : price(one.day)}</span>
      </>
    ),
  },
  { head: "Turns off", number: true, cell: (one) => (one.end ? <Distance at={one.end} /> : "it is off") },
  { head: "Change", cell: (one) => <Switch pool={one} /> },
];

export const All = ({ pools }: { pools: Pool[] }) =>
  pools.length > 0 ? (
    <DataTable label="Pools" columns={COLUMNS} rows={pools} rowId={(one) => one.name} needs="much" />
  ) : (
    <Empty icon={Timer} title="No pool is described" action={<CopyText text={POOL} what="the lines for a pool" />}>
      Describe one in config.toml, with the most dollars that it may cost in 24 hours. It starts nothing until you turn it
      on here.
    </Empty>
  );

/** Turns a pool on or off, each after a question. */
function Switch({ pool }: { pool: Pool }) {
  const [asks, setAsks] = useState<"on" | "off" | null>(null);
  const close = () => setAsks(null);
  return (
    <>
      <span className="flex gap-2">
        {/* On again agrees to what the config says by now. */}
        {pool.state !== "turning-off" && (
          <Button onClick={() => setAsks("on")}>{pool.state === "off" ? "Turn on" : "Agree again"}</Button>
        )}
        {pool.state === "on" && <Button onClick={() => setAsks("off")}>Turn off</Button>}
      </span>
      {asks === "on" && <TurnOn name={pool.name} onClose={close} />}
      {asks === "off" && (
        <EndingWhole
          title={`Turn off pool ${pool.name}`}
          yes="Turn it off"
          name={pool.name}
          end={(typed) => turnPoolOff(pool.name, typed)}
          onClose={close}
        >
          <p>
            This ends {servers(pool.waiting.length)} that {pool.waiting.length === 1 ? "waits" : "wait"}. Those in use go on.
          </p>
        </EndingWhole>
      )}
    </>
  );
}

function TurnOn({ name, onClose }: { name: string; onClose: () => void }) {
  // Asked once, or the price that a person reads here could change under their hands.
  const { data: plan, error } = useQuery({
    queryKey: ["quote", "pool", name],
    queryFn: ({ signal }) => quotePool(name, signal),
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 0,
  });
  const { go, sending, refused } = useFleetsChange((seen: PoolPlan) => turnPoolOn(seen), onClose);
  return (
    <Question
      title={`Turn on pool ${name}`}
      yes={sending ? "Turning on" : "Turn it on"}
      ready={plan !== undefined}
      sending={sending}
      onYes={() => plan && go(plan)}
      onNo={onClose}
    >
      {plan ? <Plan plan={plan} /> : !error && <p className="text-fg-2">Asking the provider for the price.</p>}
      <Refusal why={refused ?? (error ? asServiceError(error) : null)} />
    </Question>
  );
}

export const Plan = ({ plan }: { plan: PoolPlan }) => (
  <>
    <p>From then on servers are started without a question, up to {price(plan.day)} in 24 hours.</p>
    <Facts
      facts={[
        ["Servers", `${plan.ready} of ${plan.server_type} wait, ${PAID[plan.paid]}`],
        ["A later one", plan.need && `may be another type that has ${plan.need}, for the same price or less`],
        ["Where", `${plan.region} at ${plan.provider}`],
        ["Account", plan.account],
        ["Waiting costs", `${price(plan.waiting_per_hour)} an hour`],
        ["Each one ends", `by itself after ${plan.hours}h`],
        ["Turns itself off", `after ${count(plan.days, "day")}`],
        ["Never more than", `${price(plan.max_usd)} until then`],
        ["Rests", `after ${plan.idle} without a request`],
        ["Only", plan.open],
      ]}
    />
  </>
);
