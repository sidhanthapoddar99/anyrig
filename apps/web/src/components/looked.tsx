import type { Look } from "@/lib/hooks/use-look";
import { Refusal } from "./refusal";
import { Button } from "./ui/button";

interface Props {
  look: Pick<Look<unknown>, "asks" | "wrong" | "again">;
  /** What the button does, such as "Look now". */
  act: string;
  /** What is said while it goes on. */
  asking: string;
  /** What stands there otherwise. */
  children?: string;
}

/** What is kept, and the way to something newer. That connects to a server or a provider, so it needs a press. */
export const Looked = ({ look: { asks, wrong, again }, act, asking, children }: Props) => (
  <div>
    <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
      <p className="text-fg-2" role="status">
        {asks ? asking : children}
      </p>
      <Button onClick={again} disabled={asks}>
        {act}
      </Button>
    </div>
    {!asks && wrong && (
      <div className="mt-2">
        <Refusal why={wrong} />
      </div>
    )}
  </div>
);
