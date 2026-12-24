import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

/** One line of text. `aria-invalid` turns its frame to the colour of an error. */
export function Input({ className, ...rest }: ComponentProps<"input">) {
  return (
    <input
      className={cn(
        "h-7 w-full min-w-0 rounded-md border border-border-2 bg-bg-1 px-2.5 text-sm placeholder:text-fg-2 disabled:opacity-60 aria-invalid:border-bad",
        className,
      )}
      {...rest}
    />
  );
}
