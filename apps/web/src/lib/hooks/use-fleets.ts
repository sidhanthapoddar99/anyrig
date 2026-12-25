import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { asServiceError } from "@/lib/api";

/** These change while the page is open: a fleet works, and a model gets requests. */
const AGAIN = 5000;

const FLEETS = "fleets";

/** Reads fleets, pools or models, again and again while the page is open. It asks no provider. */
export function useFleets<T>(what: string[], read: (signal: AbortSignal) => Promise<T>) {
  const { data, error } = useQuery({
    queryKey: [FLEETS, ...what],
    queryFn: ({ signal }) => read(signal),
    placeholderData: keepPreviousData,
    refetchInterval: AGAIN,
  });
  return { said: data ?? null, wrong: error ? asServiceError(error) : null };
}

/** Sends one change, and reads all of them again once it stands. */
export function useFleetsChange<T>(change: (what: T) => Promise<unknown>, onDone: () => void) {
  const client = useQueryClient();
  const work = useMutation({
    mutationFn: change,
    onSuccess: async () => {
      onDone();
      await client.invalidateQueries({ queryKey: [FLEETS] });
    },
  });
  return {
    go: work.mutate,
    sending: work.isPending,
    refused: work.error ? asServiceError(work.error) : null,
    forget: work.reset,
  };
}
