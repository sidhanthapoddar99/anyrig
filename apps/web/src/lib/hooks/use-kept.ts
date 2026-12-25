import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { askRunUse, askServersUse, asServiceError, type RunReport, type ServersUse } from "@/lib/api";
import type { Look } from "./use-look";

/** The service writes something new down once a minute, so asking more often finds nothing. */
const EVERY = 60_000;

/**
 * Reads what the service keeps, again and again while the page is open, because that asks nobody else. Only
 * `again` makes it connect to a server or ask a provider, and only a person's press calls that.
 */
function useKept<T>(what: string[], ask: (look: boolean, signal?: AbortSignal) => Promise<T>): Look<T> {
  const queryKey = ["look", ...what];
  const client = useQueryClient();
  const kept = useQuery({ queryKey, queryFn: ({ signal }) => ask(false, signal), refetchInterval: EVERY });
  const now = useMutation({
    mutationFn: () => ask(true),
    onMutate: () => client.cancelQueries({ queryKey }),
    onSuccess: (said) => client.setQueryData(queryKey, said),
  });
  const error = now.error ?? kept.error;
  return {
    said: kept.data ?? null,
    at: kept.dataUpdatedAt > 0 ? new Date(kept.dataUpdatedAt).toISOString() : null,
    asks: kept.isLoading || now.isPending,
    wrong: error ? asServiceError(error) : null,
    again: () => now.mutate(),
  };
}

/** How busy the open servers are, or this one. */
export const useServersUse = (server?: string): Look<ServersUse> =>
  useKept(["usage", server ?? "all"], (look, signal) => askServersUse({ server, look }, signal));

/** What this run used. */
export const useRunUse = (run: string): Look<RunReport> =>
  useKept(["run-use", run], (look, signal) => askRunUse({ run, look }, signal));
