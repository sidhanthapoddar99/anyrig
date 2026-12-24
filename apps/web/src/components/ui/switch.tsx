import { Switch as Base } from "radix-ui";
import type { ComponentProps } from "react";

export function Switch(props: Omit<ComponentProps<typeof Base.Root>, "className">) {
  return (
    <Base.Root
      className="inline-flex h-5 w-9 shrink-0 items-center rounded-full border border-border-2 bg-bg-3 p-0.5 transition-colors disabled:opacity-60 data-[state=checked]:border-main data-[state=checked]:bg-main"
      {...props}
    >
      <Base.Thumb className="block size-3.5 rounded-full bg-fg-2 transition-transform data-[state=checked]:translate-x-4 data-[state=checked]:bg-on-main" />
    </Base.Root>
  );
}
