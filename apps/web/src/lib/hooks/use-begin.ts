import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { asServiceError, type Job, jobsQuery } from "@/lib/api";

/** Puts a piece of work on the list at once. The service tells it a moment later, and again as it goes on. */
function put(jobs: Job[] | undefined, job: Job): Job[] {
  const others = (jobs ?? []).filter((one) => one.key !== job.key);
  return [job, ...others];
}

/** Hands work to the service and goes to its page. The work goes on without this page from then on. */
export function useBegin<T>(begin: (what: T) => Promise<Job>, onBegun?: (job: Job) => void) {
  const client = useQueryClient();
  const navigate = useNavigate();
  const work = useMutation({
    mutationFn: begin,
    onSuccess: (job) => {
      client.setQueryData(jobsQuery.queryKey, (jobs) => put(jobs, job));
      onBegun?.(job);
      void navigate({ to: "/job/$key", params: { key: job.key } });
    },
  });
  return {
    begin: work.mutate,
    sending: work.isPending,
    refused: work.error ? asServiceError(work.error) : null,
    forget: work.reset,
  };
}
