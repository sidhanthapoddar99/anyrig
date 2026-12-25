import { useMutation, useQueryClient } from "@tanstack/react-query";
import { asServiceError } from "@/lib/api";
import { type Look, useLook } from "./use-look";

/** A question that is on its way, with what it is about. */
interface Question<T> {
  about: string[];
  ask: () => Promise<T>;
}

/**
 * A look whose first answer is what the service keeps, because a page that opens never asks for what costs money.
 * Only `again` sends the question to the providers. It gets what stood on the page, with the price that was seen.
 */
export function useKeptLook<T>(what: string[], kept: (signal: AbortSignal) => Promise<T>, asked: (shown: T | null) => Promise<T>): Look<T> {
  const client = useQueryClient();
  const look = useLook(what, kept);
  // The question carries what it is about, because a person may pick another month while it is on its way.
  const again = useMutation({
    mutationFn: ({ ask }: Question<T>) => ask(),
    onSuccess: (said, { about }) => client.setQueryData(["look", ...about], said),
  });
  const isAboutThis = again.variables?.about.join("\n") === what.join("\n");
  return {
    ...look,
    asks: look.asks || again.isPending,
    wrong: again.error && isAboutThis ? asServiceError(again.error) : look.wrong,
    again: () => {
      if (!again.isPending) again.mutate({ about: what, ask: () => asked(look.said) });
    },
  };
}
