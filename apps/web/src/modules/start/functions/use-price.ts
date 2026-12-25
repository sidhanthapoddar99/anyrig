import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { asServiceError, quoteStart, type ServiceError, type StartQuote } from "@/lib/api";
import { useSettled } from "@/lib/hooks/use-settled";
import type { StartForm } from "@/lib/start-fields";

export interface Price {
  /** What is known. While a new one is on its way it is the one of a moment ago. */
  quote: StartQuote | null;
  /** Why there is none. */
  wrong: ServiceError | null;
  /** Whether both are for the form as it stands there now. */
  fresh: boolean;
}

/** The price of the form as it stands there, asked again after each change and once a minute. */
export function usePrice(form: StartForm): Price {
  const asked = useSettled(form);
  const isEmpty = form.server_type.trim() === "";
  const { data, error, isFetching, isPlaceholderData } = useQuery({
    queryKey: ["quote", "start", asked],
    queryFn: ({ signal }) => quoteStart(asked, signal),
    enabled: asked.server_type.trim() !== "",
    placeholderData: keepPreviousData,
    staleTime: 0,
    gcTime: 0,
    refetchInterval: 60_000,
  });
  if (isEmpty) return { quote: null, wrong: null, fresh: true };
  const fresh = asked === form && !isFetching && !isPlaceholderData;
  // An old price beside a refusal would look like its reason.
  return { quote: error ? null : (data ?? null), wrong: error ? asServiceError(error) : null, fresh };
}
