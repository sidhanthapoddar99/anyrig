import { Check, ChevronDown } from "lucide-react";
import { Select as Base } from "radix-ui";
import { cn } from "@/lib/utils";

interface Props {
  value: string;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
  disabled?: boolean;
  /** The ID of the text that names it, and of the one that explains it. */
  labelledBy: string;
  describedBy?: string;
  className?: string;
}

/** One of a few words. */
export function Select({ value, options, onChange, disabled, labelledBy, describedBy, className }: Props) {
  return (
    <Base.Root value={value} onValueChange={onChange} disabled={disabled}>
      <Base.Trigger
        aria-labelledby={labelledBy}
        aria-describedby={describedBy}
        className={cn(
          "inline-flex h-7 min-w-40 items-center justify-between gap-2 rounded-md border border-border-2 bg-bg-1 px-2.5 text-sm hover:bg-bg-3 disabled:opacity-60",
          className,
        )}
      >
        <span className="truncate">
          <Base.Value />
        </span>
        <ChevronDown className="size-4 text-fg-2" aria-hidden />
      </Base.Trigger>
      <Base.Portal>
        <Base.Content
          position="popper"
          sideOffset={4}
          className="z-50 max-h-80 min-w-(--radix-select-trigger-width) overflow-auto rounded-md border border-border-2 bg-bg-float p-1"
        >
          <Base.Viewport>
            {options.map((option) => (
              <Base.Item
                key={option.value}
                value={option.value}
                className="flex h-7 cursor-pointer items-center justify-between gap-4 rounded-sm px-2 text-sm outline-none data-highlighted:bg-bg-3"
              >
                <Base.ItemText>{option.label}</Base.ItemText>
                <Base.ItemIndicator>
                  <Check className="size-4" aria-hidden />
                </Base.ItemIndicator>
              </Base.Item>
            ))}
          </Base.Viewport>
        </Base.Content>
      </Base.Portal>
    </Base.Root>
  );
}
