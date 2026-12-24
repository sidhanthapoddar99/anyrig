import { Check } from "lucide-react";
import { DropdownMenu as Base } from "radix-ui";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "@/lib/utils";

const ROW =
  "flex min-h-7 cursor-pointer items-center gap-2 rounded-sm px-2 text-sm outline-none data-highlighted:bg-bg-3 [&_svg]:size-4 [&_svg]:shrink-0";

export const Menu = Base.Root;
export const MenuTrigger = Base.Trigger;
export const MenuChoices = Base.RadioGroup;

export function MenuContent({ className, ...rest }: ComponentProps<typeof Base.Content>) {
  return (
    <Base.Portal>
      <Base.Content
        sideOffset={4}
        collisionPadding={8}
        className={cn("z-50 max-h-80 min-w-48 overflow-auto rounded-md border border-border-2 bg-bg-float p-1", className)}
        {...rest}
      />
    </Base.Portal>
  );
}

export const MenuItem = ({ className, ...rest }: ComponentProps<typeof Base.Item>) => (
  <Base.Item className={cn(ROW, className)} {...rest} />
);

/** One of several, with a mark at the one that is chosen. */
export const MenuChoice = ({ value, children }: { value: string; children: ReactNode }) => (
  <Base.RadioItem value={value} className={ROW}>
    <span className="flex min-w-0 flex-1 items-center gap-2 truncate">{children}</span>
    <Base.ItemIndicator>
      <Check aria-hidden />
    </Base.ItemIndicator>
  </Base.RadioItem>
);

export const MenuHeading = ({ children }: { children: ReactNode }) => (
  <Base.Label className="px-2 py-1 text-xs text-fg-2">{children}</Base.Label>
);

export const MenuLine = () => <Base.Separator className="-mx-1 my-1 h-px bg-border-1" />;
