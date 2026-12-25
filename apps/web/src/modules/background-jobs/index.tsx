import { Terminal } from "lucide-react";
import { useState } from "react";
import { Asked } from "@/components/asked";
import { Badge } from "@/components/badge";
import { Callout } from "@/components/callout";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { Moment } from "@/components/moment";
import { Page } from "@/components/page";
import { Button } from "@/components/ui/button";
import { type BackgroundJob, backgroundJobs } from "@/lib/api";
import { jobTone } from "@/lib/background-state";
import { useLook } from "@/lib/hooks/use-look";
import type { PageProps } from "@/lib/page-props";
import { length } from "@/lib/time";
import { OneJob } from "./components/one-job";

/** The word stands in the badge and the reason below it, because a badge never breaks. */
function State({ job }: { job: BackgroundJob }) {
  const [word, ...why] = job.state_words.split(": ");
  return (
    <>
      <Badge tone={jobTone(job)}>{word}</Badge>
      {why.length > 0 && <span className="mt-1 block text-xs text-fg-2">{why.join(": ")}</span>}
    </>
  );
}

/** The commands that go on without this computer. */
export function BackgroundJobs({ page }: PageProps) {
  const look = useLook(["background"], (signal) => backgroundJobs(true, signal));
  const [opened, setOpened] = useState<string | null>(null);
  const jobs = look.said?.jobs ?? [];
  const one = jobs.find(({ id }) => id === opened);
  const columns: Column<BackgroundJob>[] = [
    {
      head: "Job",
      cell: (job) => (
        <Button aria-expanded={job.id === opened} onClick={() => setOpened(job.id === opened ? null : job.id)}>
          {job.name}
        </Button>
      ),
    },
    {
      head: "State",
      cell: (job) => (
        <>
          <State job={job} />
          {job.is_old && <span className="block text-xs text-fg-2">not seen lately</span>}
        </>
      ),
    },
    { head: "Server", cell: (job) => job.server_name ?? "none" },
    { head: "Project", cell: (job) => job.project ?? "none" },
    { head: "Started", cell: (job) => <Moment at={job.started_at} unknown="not yet" /> },
    { head: "Took", number: true, cell: (job) => (job.seconds === null ? "not known" : length(job.seconds * 1000)) },
    { head: "Last line", cell: (job) => <span className="font-mono text-xs wrap-anywhere">{job.last_line}</span> },
  ];
  return (
    <Page title={page.title} question={page.question}>
      <div className="flex flex-col gap-3">
        <p className="text-fg-2">
          A job goes on when you close this page or this computer. While this computer is on, the background service brings
          the output here by itself.
        </p>
        <Asked look={look} asking="Asking the servers how their jobs stand." />
        {look.said?.damaged.map(({ message, fix }) => (
          <Callout key={message} tone="bad" title={message}>
            {fix}
          </Callout>
        ))}
      </div>
      {one && <OneJob key={one.id} line={one} onChange={look.again} />}
      {jobs.length > 0 ? (
        <DataTable label="Background jobs" columns={columns} rows={jobs} rowId={({ id }) => id} needs="much" />
      ) : (
        look.said && (
          <Empty icon={Terminal} title="No background job yet">
            Leave a command on a server with anyrig exec --background, or rent one for it with anyrig jobs start.
          </Empty>
        )
      )}
    </Page>
  );
}
