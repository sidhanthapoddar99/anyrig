import { Check, Copy } from "lucide-react";
import { useEffect, useState } from "react";
import { cn } from "@/lib/utils";
import { Button } from "./ui/button";

interface Props {
  text: string;
  /** What is copied, for a screen reader: "Copy the command". */
  what: string;
  className?: string;
}

/** Text to take along: a command, or lines for the config file. */
export function CopyText({ text, what, className }: Props) {
  const [done, setDone] = useState<"copied" | "failed" | null>(null);
  useEffect(() => {
    if (!done) return;
    const timer = setTimeout(() => setDone(null), 2000);
    return () => clearTimeout(timer);
  }, [done]);
  const copy = () =>
    navigator.clipboard.writeText(text).then(
      () => setDone("copied"),
      () => setDone("failed"),
    );
  return (
    <div className={cn("flex items-start gap-2 rounded-md border border-border-1 bg-bg-2 py-1 pr-1 pl-3 text-left", className)}>
      {/* A long line scrolls inside its box, so the keyboard has to reach it. */}
      <pre tabIndex={0} className="min-w-0 flex-1 overflow-x-auto py-1 font-mono text-xs leading-5">{text}</pre>
      <Button look="bare" shape="icon" onClick={copy} aria-label={`Copy ${what}`}>
        {done === "copied" ? <Check aria-hidden /> : <Copy aria-hidden />}
      </Button>
      <span className="sr-only" role="status">
        {done === "copied" && "Copied"}
        {done === "failed" && "It could not be copied. Select the text and copy it by hand."}
      </span>
    </div>
  );
}
