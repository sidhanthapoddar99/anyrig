import { Loader, OctagonAlert } from "lucide-react";
import { PageLink } from "@/components/page-link";
import { buttonLook } from "@/components/ui/button";
import type { Job } from "@/lib/api";
import { useJobs } from "@/lib/hooks/use-snapshot";
import { isAtWork } from "@/lib/job-state";
import { cn } from "@/lib/utils";

/** The page of the only one, or the list when there are several. */
const pageOf = ([first, ...others]: Job[]) => (first && others.length === 0 ? `/job/${first.key}` : "/servers/running");

/** What is at work now, and what has failed and was not taken away yet. It stands in the header of every page. */
export function WorkMark() {
  const jobs = useJobs();
  const working = jobs.filter(isAtWork);
  const failed = jobs.filter((job) => job.state === "failed");
  return (
    <div role="status" className="flex items-center gap-1 whitespace-nowrap">
      {failed.length > 0 && (
        <PageLink to={pageOf(failed)} className={cn(buttonLook({ look: "bare" }), "text-bad hover:text-bad")}>
          <OctagonAlert aria-hidden />
          {failed.length} failed
        </PageLink>
      )}
      {working.length > 0 && (
        <PageLink to={pageOf(working)} className={buttonLook({ look: "bare" })}>
          <Loader className="motion-safe:animate-spin" aria-hidden />
          {working.length} at work
        </PageLink>
      )}
    </div>
  );
}
