import { useMutation, useQueryClient } from "@tanstack/react-query";
import { asServiceError, changeSetting, snapshotQuery } from "@/lib/api";
import { say } from "@/lib/stores/notice";

/** Writes one setting. `change(null)` takes it back to the default. */
export function useChangeSetting(key: string) {
  const client = useQueryClient();
  const change = useMutation({
    mutationFn: (value: unknown) => changeSetting(key, value),
    onSuccess: async (now) => {
      // An answer that was asked for before the change must not come in after it.
      await client.cancelQueries(snapshotQuery);
      client.setQueryData(snapshotQuery.queryKey, now);
      say("Saved in config.toml");
    },
  });
  return {
    change: change.mutate,
    saving: change.isPending,
    /** What the service said against the last change. */
    refused: change.error ? asServiceError(change.error) : null,
    forget: change.reset,
  };
}
