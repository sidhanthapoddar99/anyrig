import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { asServiceError, type ServiceError } from "@/lib/api";

export interface Look<T> {
  /** What they said last. It stays beside the reason why there is no newer answer. */
  said: T | null;
  /** When that was. Null before the first answer. */
  at: string | null;
  asks: boolean;
  wrong: ServiceError | null;
  again: () => void;
}

/**
 * Asks the providers something that changes nothing. They are asked when a page opens and then only when a
 * person wants it, because each question goes out to every account.
 */
export function useLook<T>(what: string[], ask: (signal: AbortSignal) => Promise<T>, enabled = true): Look<T> {
  const { data, dataUpdatedAt, error, isFetching, refetch } = useQuery({
    queryKey: ["look", ...what],
    queryFn: ({ signal }) => ask(signal),
    enabled,
    placeholderData: keepPreviousData,
    staleTime: Number.POSITIVE_INFINITY,
    refetchOnReconnect: false,
    refetchOnWindowFocus: false,
  });
  return {
    said: data ?? null,
    at: dataUpdatedAt > 0 ? new Date(dataUpdatedAt).toISOString() : null,
    asks: isFetching,
    wrong: error ? asServiceError(error) : null,
    again: () => void refetch(),
  };
}
