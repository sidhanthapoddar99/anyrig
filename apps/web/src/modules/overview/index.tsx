import { PageLink } from "@/components/page-link";
import { CircleCheck } from "lucide-react";
import { Callout, Notice, Problem } from "@/components/callout";
import { Card } from "@/components/card";
import { Days } from "@/components/chart/days";
import { Runs } from "@/components/list/runs";
import { OpenServers } from "@/components/list/servers";
import { Page, Part } from "@/components/page";
import { NotWatched } from "@/components/not-watched";
import { Unread } from "@/components/unread";
import { buttonLook } from "@/components/ui/button";
import type { Job } from "@/lib/api";
import { useJobs, useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { FirstSteps } from "./components/first-steps";
import { Numbers } from "./components/numbers";
import { Stays } from "./components/stays";
import { Waits } from "./components/waits";

const FEW = 5;
/** All of them stand on the page of the problems. */
const FEW_NOTICES = 3;

/** Work that failed, and whether something of it may still cost money. */
const Failed = ({ job }: { job: Job }) => (
  <Callout tone="bad" title={job.title}>
    <p>{job.failure?.left.says}</p>
    <PageLink to={`/job/${job.key}`} className="mt-1 inline-block text-fg-1 underline underline-offset-2">
      See what happened
    </PageLink>
  </Callout>
);

const More = ({ to }: { to: string }) => (
  <PageLink to={to} className={buttonLook({ look: "bare" })}>
    See all
  </PageLink>
);

/** What runs, what it costs and what needs a person. A new computer sees the first steps instead. */
export function Overview({ page }: PageProps) {
  const { servers, open_servers, kept, runs, spending, problems, notices, computer } = useSnapshot();
  const failed = useJobs().filter((job) => job.state === "failed");
  const needsNobody = problems.length === 0 && failed.length === 0;
  const open = servers.filter((server) => server.open);
  // A record that cannot be read proves that something has run here.
  const isNew = servers.length === 0 && open_servers === 0 && kept.length === 0 && !spending.at_least;
  return (
    <Page title={page.title} question={page.question} width="overview">
      {!needsNobody && (
        <Part title="Needs you">
          {problems.map((problem) => (
            <Problem key={problem.message} problem={problem} />
          ))}
          {failed.map((job) => (
            <Failed key={job.key} job={job} />
          ))}
        </Part>
      )}
      {notices.length > 0 && (
        <Part title="Worth a look" side={notices.length > FEW_NOTICES && <More to="/health/problems" />}>
          {notices.slice(0, FEW_NOTICES).map((notice) => (
            <Notice key={notice.id} notice={notice} />
          ))}
        </Part>
      )}
      {computer.newer && (
        <Callout tone="info" title={`anyrig ${computer.newer} is out. This is ${computer.version}.`}>
          Update with: anyrig update
        </Callout>
      )}
      {isNew ? (
        <FirstSteps />
      ) : (
        <>
          <Numbers />
          <Stays />
          <Waits />
          {needsNobody && (
            <p className="flex items-center gap-2 text-fg-2">
              <CircleCheck className="size-4 text-good" aria-hidden />
              Nothing needs you.
            </p>
          )}
          <Part title="Open servers" side={<More to="/servers/running" />}>
            <Unread />
            {open.length > 0 && <OpenServers servers={open} />}
            <NotWatched />
            {open_servers === 0 && <p className="text-fg-2">No server runs now.</p>}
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
