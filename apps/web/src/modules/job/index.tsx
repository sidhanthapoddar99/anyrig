import { useMutation } from "@tanstack/react-query";
import { Ban, Circle, CircleCheck, CircleDot, type LucideIcon } from "lucide-react";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { PageLink } from "@/components/page-link";
import { Callout } from "@/components/callout";
import { CopyText } from "@/components/copy-text";
import { Facts } from "@/components/facts";
import { JobBadge } from "@/components/list/jobs";
import { NoSuch } from "@/components/no-such";
import { Page, Part } from "@/components/page";
import { Refusal } from "@/components/refusal";
import { Button, buttonLook } from "@/components/ui/button";
import { Confirm } from "@/components/ui/dialog";
import { asServiceError, forgetJob, type Job, type Step, stopJob } from "@/lib/api";
import { useJobs, useSnapshot } from "@/lib/hooks/use-snapshot";
import { isAtWork, mayCost, STEP_SAYS } from "@/lib/job-state";
import { say } from "@/lib/stores/notice";
import { unbroken } from "@/lib/time";

const STEP_ICON: Record<Step["state"], [LucideIcon, string]> = {
  "to-do": [Circle, "text-fg-3"],
  now: [CircleDot, "text-info motion-safe:animate-pulse"],
  done: [CircleCheck, "text-good"],
  "not-done": [Ban, "text-bad"],
};

/** One start, extension or end: how far it is, and what came of it. It goes on when this page is closed. */
export function JobPage({ jobKey }: { jobKey: string }) {
  const job = useJobs().find((one) => one.key === jobKey);
  if (!job) return <NoSuch what="piece of work" listed="/servers/running" />;
  return (
    <Page title={job.title} mark={<JobBadge job={job} />} side={<Buttons job={job} />} width="overview">
      {job.failure && (
        // What a person stopped is nothing bad.
        <Callout tone={job.state === "stopped" ? "plain" : "bad"} title={job.failure.refusal.message}>
          <p>{job.failure.refusal.fix}</p>
        </Callout>
      )}
      {job.failure && (
        <Callout tone={mayCost(job) ? "warn" : "plain"} title={job.failure.left.says}>
          <Servers ids={job.failure.left.may_run} />
        </Callout>
      )}
      <Part title="Steps">
        <ol className="flex flex-col gap-2 rounded-card border border-border-1 p-4" aria-live="polite">
          {job.steps.map((step) => (
            <StepRow key={step.says} step={step} isStopped={job.state === "stopped"} />
          ))}
        </ol>
      </Part>
      {job.notes.map((note) => (
        <p key={note} className="text-fg-2 wrap-anywhere">
          {note}.
        </p>
      ))}
      {job.says && (
        <Part title="What came of it">
          <p className="wrap-anywhere">{unbroken(job.says)}</p>
          {job.facts.length > 0 && <Facts facts={job.facts.map(({ name, value }) => [name, <Value key={name} text={value} />])} />}
          <Servers ids={job.servers} />
        </Part>
      )}
    </Page>
  );
}

const StepRow = ({ step, isStopped }: { step: Step; isStopped: boolean }) => {
  const [Icon, its] = STEP_ICON[step.state];
  const look = isStopped && step.state === "not-done" ? "text-fg-2" : its;
  return (
    <li className="flex gap-3" aria-current={step.state === "now" ? "step" : undefined}>
      <Icon className={`mt-0.5 size-4 shrink-0 ${look}`} aria-hidden />
      <span className={step.state === "to-do" ? "text-fg-2" : undefined}>
        {step.says}
        <span className="sr-only">, {STEP_SAYS[step.state]}</span>
      </span>
    </li>
  );
};

/** A command is there to be taken along. */
const Value = ({ text }: { text: string }) =>
  text.startsWith("anyrig ") ? <CopyText text={text} what="the command" /> : unbroken(text);

/** The way to each server that is known here. One that was never written down has no page. */
function Servers({ ids }: { ids: string[] }) {
  const known = useSnapshot().servers.filter((server) => ids.includes(server.id));
  if (known.length === 0) return null;
  return (
    <p className="mt-1 flex flex-wrap gap-x-4 gap-y-1">
      {known.map((server) => (
        <PageLink key={server.id} to={`/server/${server.id}`} className="text-fg-1 underline underline-offset-2">
          See {server.name}
        </PageLink>
      ))}
    </p>
  );
}

function Buttons({ job }: { job: Job }) {
  const [asked, setAsked] = useState(false);
  const navigate = useNavigate();
  const stop = useMutation({ mutationFn: () => stopJob(job.key) });
  const forget = useMutation({
    mutationFn: () => forgetJob(job.key),
    onSuccess: () => {
      say("Taken off the list");
      void navigate({ to: "/$section/$page", params: { section: "servers", page: "running" } });
    },
  });
  const error = stop.error ?? forget.error;
  return (
    <div className="flex flex-wrap items-center gap-2">
      {error && <Refusal why={asServiceError(error)} />}
      {job.kind === "start" && isAtWork(job) && (
        <Button disabled={job.state === "stopping" || stop.isPending} onClick={() => setAsked(true)}>
          Stop it
        </Button>
      )}
      {job.kind === "start" && job.state === "failed" && (
        <PageLink to="/servers/start" className={buttonLook()}>
          Back to the form
        </PageLink>
      )}
      {!isAtWork(job) && (
        <Button disabled={forget.isPending} onClick={() => forget.mutate()}>
          Take it off the list
        </Button>
      )}
      <Confirm open={asked} title="Stop this start?" yes="Stop it" onYes={() => stop.mutate()} onNo={() => setAsked(false)}>
        What it has started is ended, and what was on it is lost.
      </Confirm>
    </div>
  );
}
