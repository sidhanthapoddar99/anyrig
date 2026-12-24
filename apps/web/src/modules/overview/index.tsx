import { PageLink } from "@/components/page-link";
import { CircleCheck } from "lucide-react";
import { Callout, Problem } from "@/components/callout";
import { Card } from "@/components/card";
import { Days } from "@/components/chart/days";
import { Runs } from "@/components/list/runs";
import { OpenServers } from "@/components/list/servers";
import { Page, Part } from "@/components/page";
import { buttonLook } from "@/components/ui/button";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { FirstSteps } from "./components/first-steps";
import { Numbers } from "./components/numbers";

const FEW = 5;

const More = ({ to }: { to: string }) => (
  <PageLink to={to} className={buttonLook({ look: "bare" })}>
    See all
  </PageLink>
);

/** What runs, what it costs and what needs a person. A new computer sees the first steps instead. */
export function Overview({ page }: PageProps) {
  const { servers, runs, spending, problems, computer } = useSnapshot();
  const open = servers.filter((server) => server.open);
  return (
    <Page title={page.title} question={page.question} width="overview">
      {problems.length > 0 && (
        <Part title="Needs you">
          {problems.map((problem) => (
            <Problem key={problem.message} problem={problem} />
          ))}
        </Part>
      )}
      {computer.newer && (
        <Callout tone="info" title={`anyrig ${computer.newer} is out. This is ${computer.version}.`}>
          Update with: anyrig update
        </Callout>
      )}
      {servers.length === 0 ? (
        <FirstSteps />
      ) : (
        <>
          <Numbers />
          {problems.length === 0 && (
            <p className="flex items-center gap-2 text-fg-2">
              <CircleCheck className="size-4 text-good" aria-hidden />
              Nothing needs you.
            </p>
          )}
          <Part title="Open servers" side={<More to="/servers/running" />}>
            {open.length > 0 ? <OpenServers servers={open} /> : <p className="text-fg-2">No server runs now.</p>}
          </Part>
          <Part title="Cost of each day" side={<More to="/spending/cost" />}>
            <Card>
              <Days days={spending.days} />
            </Card>
          </Part>
          {runs.length > 0 && (
            <Part title="Last commands" side={<More to="/runs/commands" />}>
              <Runs runs={runs.slice(0, FEW)} />
            </Part>
          )}
        </>
      )}
    </Page>
  );
}
