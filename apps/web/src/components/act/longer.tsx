import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Quoted } from "@/components/quoted";
import { Refusal } from "@/components/refusal";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Question } from "@/components/ui/question";
import { asServiceError, type Extension, extend, quoteExtension, type Server } from "@/lib/api";
import { useBegin } from "@/lib/hooks/use-begin";
import { useSettled } from "@/lib/hooks/use-settled";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { capPlaces, EXTENSION } from "@/lib/quote";

/** Lets a server run longer, after its new end and what that adds stood there. */
export function Longer({ server }: { server: Server }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button onClick={() => setOpen(true)}>Run longer</Button>
      {open && <Ask server={server} onNo={() => setOpen(false)} />}
    </>
  );
}

function Ask({ server, onNo }: { server: Server; onNo: () => void }) {
  const { limits } = useSnapshot();
  const [time, setTime] = useState("");
  const asked = useSettled(time.trim());
  const { data, error, isFetching, isPlaceholderData } = useQuery({
    queryKey: ["quote", "extend", server.id, asked],
    queryFn: ({ signal }) => quoteExtension(server.id, asked, signal),
    enabled: asked !== "",
    placeholderData: keepPreviousData,
    staleTime: 0,
    gcTime: 0,
    refetchInterval: 60_000,
  });
  const { begin, sending, refused, forget } = useBegin((quote: Extension) => extend(server.id, quote));
  const settled = asked === time.trim() && !isFetching && !isPlaceholderData;
  const quote = asked && !error ? (data ?? null) : null;
  const why = refused ?? (error && settled ? asServiceError(error) : null);
  const ready = settled && quote !== null;
  return (
    <Question
      title={`Let ${server.name} run longer`}
      yes={sending ? "Asking for the later end" : "Let it run longer"}
      ready={ready}
      sending={sending}
      onYes={() => quote && begin(quote)}
      onNo={onNo}
    >
      <div>
        <label htmlFor="longer" className="block">
          How much longer?
        </label>
        <Input
          id="longer"
          className="mt-1.5 max-w-40"
          value={time}
          placeholder="1h"
          autoComplete="off"
          aria-invalid={why !== null || undefined}
          aria-describedby="longer-says"
          onChange={(event) => {
            setTime(event.target.value);
            forget();
          }}
        />
        {/* Room for the longest sentence that usually comes here. */}
        <div id="longer-says" className="mt-1.5 min-h-12 text-xs">
          {why ? <Refusal why={why} /> : <p className="text-fg-2">Such as 1h, 90m or 1h30m.</p>}
        </div>
      </div>
      <Quoted facts={quote?.facts ?? null} places={[...EXTENSION, ...capPlaces(limits, server.account, server.project)]} fresh={ready} />
    </Question>
  );
}
