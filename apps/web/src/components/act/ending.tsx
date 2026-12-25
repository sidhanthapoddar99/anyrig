import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Refusal } from "@/components/refusal";
import { Input } from "@/components/ui/input";
import { Question } from "@/components/ui/question";
import { asServiceError, type EndQuote, end, quoteEnd } from "@/lib/api";
import { useBegin } from "@/lib/hooks/use-begin";
import { count } from "@/lib/utils";

/** How a server's time stands behind its type: `2h 24m left`, or that nobody can tell. */
export const leftText = (left: string) =>
  ["not proved", "not known", "none"].includes(left) ? `time left ${left}` : `${left} left`;

/** Whether what was typed means exactly these servers. The service asks the same again before anything ends. */
export function isMeant({ word, servers }: Pick<EndQuote, "word" | "servers">, typed: string): boolean {
  const said = typed.trim();
  const [one, ...others] = servers;
  return said !== "" && (said === word.trim() || (others.length === 0 && said === one?.id));
}

interface Props {
  ids: string[];
  onNo: () => void;
  onBegun?: () => void;
}

/** Ends servers, after their name or their number was typed. The service says which word it wants. */
export function Ending({ ids, onNo, onBegun }: Props) {
  // It is asked once, or the servers that a person reads here could change under their hands.
  const { data: quote, error } = useQuery({
    queryKey: ["quote", "end", ids],
    queryFn: ({ signal }) => quoteEnd(ids, signal),
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 0,
  });
  const [typed, setTyped] = useState("");
  const { begin, sending, refused, forget } = useBegin(({ key }: EndQuote) => end(key, ids, typed), onBegun);
  const several = ids.length > 1;
  const yes = () => quote && begin(quote);
  const why = refused ?? (error && asServiceError(error));
  return (
    <Question
      title={several ? `End ${count(ids.length, "server")}` : "End this server"}
      yes={sending ? "Ending" : "End now"}
      ready={quote !== undefined && isMeant(quote, typed)}
      sending={sending}
      onYes={yes}
      onEnter={yes}
      onNo={onNo}
    >
      {quote && (
        <ul className="flex max-h-60 flex-col gap-2 overflow-y-auto">
          {quote.servers.map((server) => (
            <li key={server.id} className="wrap-anywhere">
              {server.name}
              <span className="block text-xs text-fg-2">
                {server.server_type} at {server.provider}, {leftText(server.time_left)}
              </span>
              <span className="block font-mono text-xs text-fg-2">{server.id}</span>
            </li>
          ))}
        </ul>
      )}
      <div>
        {quote && <p>{several ? "What is on them is lost when they end." : "What is on it is lost when it ends."}</p>}
        {/* The field stands there from the beginning, or it could not have the focus. */}
        <label htmlFor="ending" className="mt-1 block wrap-anywhere">
          {quote?.asks ?? (error ? "Nothing can be ended here now" : "Looking it up")}
        </label>
        <Input
          id="ending"
          className="mt-1.5"
          value={typed}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          onChange={(event) => {
            setTyped(event.target.value);
            forget();
          }}
        />
      </div>
      <Refusal why={why} />
    </Question>
  );
}
