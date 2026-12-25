import type { Look } from "@/lib/hooks/use-look";
import { useNow } from "@/lib/stores/clock";
import { ago } from "@/lib/time";
import { Refusal } from "./refusal";
import { Button } from "./ui/button";

interface Props {
  look: Pick<Look<unknown>, "at" | "asks" | "wrong" | "again">;
  /** What is said while they are asked, such as "Asking your accounts what they hold." */
  asking: string;
}

/** When the providers were asked, and the way to ask them again. */
export function Asked({ look: { at, asks, wrong, again }, asking }: Props) {
  const now = useNow();
  return (
    <div>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <p className="text-fg-2" role="status">
          {asks ? asking : at ? `Asked ${ago(at, now)}.` : "There is no answer yet."}
        </p>
        <Button onClick={again} disabled={asks}>
          Ask again
        </Button>
      </div>
      {!asks && wrong && (
        <div className="mt-2">
          <Refusal why={wrong} />
        </div>
      )}
    </div>
  );
}
