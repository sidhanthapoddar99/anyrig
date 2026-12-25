import { useQuery } from "@tanstack/react-query";
import { asServiceError, type Sampled, samplesOf, type ServiceError } from "@/lib/api";

/** Between two questions, as long as the command runs. That is how often its samples are written down. */
const EVERY = 5000;

/** The samples of a run. They come again while it runs, and once more when it has ended. */
export function useSamples(run: string, hasEnded: boolean): { all: Sampled | null; wrong: ServiceError | null } {
  const { data, error } = useQuery({
    queryKey: ["samples", run, hasEnded],
    queryFn: ({ signal }) => samplesOf(run, signal),
    // Those of a moment ago stay until the new ones are there, and never those of another run.
    placeholderData: (before) => (before?.run === run ? before : undefined),
    refetchInterval: hasEnded ? false : EVERY,
    staleTime: hasEnded ? Number.POSITIVE_INFINITY : 0,
  });
  return { all: data ?? null, wrong: error ? asServiceError(error) : null };
}
