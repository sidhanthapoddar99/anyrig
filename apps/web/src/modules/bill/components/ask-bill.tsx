import { useState } from "react";
import { Refusal } from "@/components/refusal";
import { Button } from "@/components/ui/button";
import type { Bills } from "@/lib/api";
import { useCalmYes } from "@/lib/hooks/use-calm-yes";
import type { Look } from "@/lib/hooks/use-look";
import { money } from "@/lib/money";

/** The way to ask the providers. A question that costs money says how much, and wants a second press. */
export function AskBill({ look: { said, asks, wrong, again } }: { look: Look<Bills> }) {
  const [sure, setSure] = useState(false);
  const calm = useCalmYes(sure);
  const price = said?.next_question ?? 0;
  const go = () => {
    setSure(false);
    again();
  };
  return (
    <div className="flex flex-col gap-2">
      <p className="text-fg-2" role="status">
        {asks ? "Reading the bills." : "This is the bill that was read last. The page never asks a provider by itself, because some charge for it."}
      </p>
      <div className="flex flex-wrap items-center gap-2">
        {sure ? (
          <>
            <span>The providers charge up to {money(price)} for this question.</span>
            <Button look="main" onClick={calm(go)}>
              Yes, ask them
            </Button>
            <Button onClick={() => setSure(false)}>No</Button>
          </>
        ) : (
          // Without a kept answer nobody knows what the question costs, so nothing can be asked yet.
          <Button disabled={asks || said === null} onClick={() => (price > 0 ? setSure(true) : go())}>
            {price > 0 ? `Ask again, up to ${money(price)}` : "Ask again"}
          </Button>
        )}
        {said && said.asked_for > 0 && <span className="text-fg-2">Asking has cost up to {money(said.asked_for)} this month.</span>}
      </div>
      {!asks && wrong && <Refusal why={wrong} />}
    </div>
  );
}
