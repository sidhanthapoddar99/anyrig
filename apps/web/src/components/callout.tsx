import { cva } from "class-variance-authority";
import type { ReactNode } from "react";
import type { Refusal } from "@/lib/api";
import type { Tone } from "@/lib/server-state";
import { TONE_ICON } from "./badge";

const look = cva("flex gap-3 rounded-card p-4", {
  variants: {
    tone: {
      good: "bg-good-soft [&>svg]:text-good",
      warn: "bg-warn-soft [&>svg]:text-warn",
      bad: "bg-bad-soft [&>svg]:text-bad",
      info: "bg-info-soft [&>svg]:text-info",
      plain: "bg-bg-2 [&>svg]:text-fg-2",
    },
  },
});

interface Props {
  tone: Tone;
  title: ReactNode;
  children?: ReactNode;
}

/** Something a person should read before the rest. */
export function Callout({ tone, title, children }: Props) {
  const Icon = TONE_ICON[tone];
  return (
    <div className={look({ tone })}>
      <Icon className="mt-0.5 size-4 shrink-0" aria-hidden />
      <div className="min-w-0 flex-1 wrap-anywhere">
        <p>{title}</p>
        {children && <div className="mt-1 text-fg-2">{children}</div>}
      </div>
    </div>
  );
}

/** What is wrong, and how to fix it. */
export const Problem = ({ problem }: { problem: Pick<Refusal, "message" | "fix"> }) => (
  <Callout tone="bad" title={problem.message}>
    {problem.fix}
  </Callout>
);
