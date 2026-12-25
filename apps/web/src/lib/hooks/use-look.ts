import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useRef } from "react";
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
 * person wants it, because each question goes out to every account. The service keeps some answers for a day, so
 * `ask` is told whether the person asked again and wants no kept one.
 */
export function useLook<T>(what: string[], ask: (signal: AbortSignal, again: boolean) => Promise<T>, enabled = true): Look<T> {
  const isAgain = useRef(false);
  const { data, dataUpdatedAt, error, isFetching, refetch } = useQuery({
    queryKey: ["look", ...what],
    queryFn: ({ signal }) => {
      const again = isAgain.current;
      isAgain.current = false;
      return ask(signal, again);
    },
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
    again: () => {
      isAgain.current = true;
      void refetch();
    },
  };
}
