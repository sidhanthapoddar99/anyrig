import { PageLink } from "@/components/page-link";
import { Part } from "@/components/page";
import type { Job } from "@/lib/api";
import { useJobs } from "@/lib/hooks/use-snapshot";
import { JOB_SAYS, mayCost } from "@/lib/job-state";
import { Badge } from "../badge";

export const JobBadge = ({ job }: { job: Job }) => {
  const { word, tone } = JOB_SAYS[job.state];
  return <Badge tone={tone}>{word}</Badge>;
};

/** What pages asked for lately, or only what one server was in. Nothing when there is none. */
export function Jobs({ server }: { server?: string }) {
  const all = useJobs();
  const jobs = server ? all.filter((job) => job.servers.includes(server)) : all;
  if (jobs.length === 0) return null;
  return (
    <Part title="Asked for here">
      <ul className="divide-y divide-border-1 rounded-card border border-border-1">
        {jobs.map((job) => (
          <li key={job.key} className="relative flex min-h-9 flex-wrap items-center gap-x-4 gap-y-1 px-4 py-2 hover:bg-bg-2">
            <span className="min-w-0 flex-1 basis-60 wrap-anywhere">
              <PageLink to={`/job/${job.key}`} className="after:absolute after:inset-0 hover:underline">
                {job.title}
              </PageLink>
              {mayCost(job) && <span className="block text-xs text-bad">It may still cost money.</span>}
            </span>
            <JobBadge job={job} />
          </li>
        ))}
      </ul>
    </Part>
  );
}
