import { PageLink } from "@/components/page-link";
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

interface Props {
  to: string;
  current: boolean;
  onClick?: () => void;
  children: ReactNode;
}

/** One row of the menu. */
export const MenuRow = ({ to, current, onClick, children }: Props) => (
  <PageLink
    to={to}
    onClick={onClick}
    aria-current={current ? "page" : undefined}
    className={cn(
      "flex h-9 items-center gap-3 rounded-md px-2 text-fg-2 transition-colors hover:bg-bg-2 hover:text-fg-1 [&>svg]:size-4 [&>svg]:shrink-0",
      current && "bg-bg-3 text-fg-1 hover:bg-bg-3",
    )}
  >
    {children}
  </PageLink>
);

/** A number that a person should see from everywhere, with what it counts for a screen reader. */
export const RowBadge = ({ number, what }: { number: number; what: string }) =>
  number > 0 && (
    <span className="min-w-5 rounded-full bg-bg-3 px-1.5 text-center text-xs leading-5 text-fg-1">
      {number}
      <span className="sr-only"> {what}</span>
    </span>
  );

export const badgeWord = (section: string) => (section === "health" ? "problems" : "open");
