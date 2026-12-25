import { cva } from "class-variance-authority";
import { PageLink } from "@/components/page-link";
import type { ReactNode } from "react";
import type { Notice as NoticeData, Problem as ProblemData } from "@/lib/api";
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

interface ProblemProps {
  problem: ProblemData;
  /** True on the page of the server it is about, which needs no way to itself. */
  here?: boolean;
}

/** What is wrong and how to fix it, with the way to the server it is about. */
export const Problem = ({ problem, here = false }: ProblemProps) => (
  <Callout tone="bad" title={problem.message}>
    <p>{problem.fix}</p>
    {problem.server && !here && (
      <PageLink to={`/server/${problem.server}`} className="mt-1 inline-block text-fg-1 underline underline-offset-2">
        See the server
      </PageLink>
    )}
  </Callout>
);

/** What is worth a word although nothing is wrong. It never calls for haste, so it stands below the problems. */
export function Notice({ notice: { message, fix, server, page } }: { notice: NoticeData }) {
  const more = server ? `/server/${server}` : page && `/${page}`;
  return (
    <Callout tone="warn" title={message}>
      <p>{fix}</p>
      {more && (
        <PageLink to={more} className="mt-1 inline-block text-fg-1 underline underline-offset-2">
          {server ? "See the server" : "See more"}
        </PageLink>
      )}
    </Callout>
  );
}
