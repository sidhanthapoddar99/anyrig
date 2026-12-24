import { cva } from "class-variance-authority";
import { CircleCheck, CircleDashed, Info, type LucideIcon, OctagonAlert, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";
import type { Tone } from "@/lib/server-state";
import { cn } from "@/lib/utils";

export const TONE_ICON: Record<Tone, LucideIcon> = {
  good: CircleCheck,
  warn: TriangleAlert,
  bad: OctagonAlert,
  info: Info,
  plain: CircleDashed,
};

const look = cva("inline-flex h-5 shrink-0 items-center gap-1 rounded-full px-2 text-xs whitespace-nowrap", {
  variants: {
    tone: {
      good: "bg-good-soft text-good",
      warn: "bg-warn-soft text-warn",
      bad: "bg-bad-soft text-bad",
      info: "bg-info-soft text-info",
      plain: "bg-bg-3 text-fg-2",
    },
  },
});

/** A state, as a word with its own sign, so the colour is never the only thing that tells it. */
export function Badge({ tone, children }: { tone: Tone; children: ReactNode }) {
  const Icon = TONE_ICON[tone];
  return (
    <span className={look({ tone })}>
      <Icon className="size-3" aria-hidden />
      {children}
    </span>
  );
}

/** A small word beside a name, such as "Soon" or "Default". */
export const Tag = ({ children, className }: { children: ReactNode; className?: string }) => (
  <span className={cn("shrink-0 rounded-full border border-border-2 px-1.5 text-xs text-fg-2", className)}>{children}</span>
);
