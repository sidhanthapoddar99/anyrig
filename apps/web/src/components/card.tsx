import { PageLink } from "@/components/page-link";
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export const Card = ({ children, className }: { children: ReactNode; className?: string }) => (
  <div className={cn("min-w-0 rounded-card bg-bg-2 p-4", className)}>{children}</div>
);

interface NumberCardProps {
  label: string;
  number: string;
  /** What stands under the number. */
  children?: ReactNode;
  /** The page that says more. The whole card leads there. */
  to?: string;
}

/** One number, with what it is above it and what to hold it against below. */
export function NumberCard({ label, number, children, to }: NumberCardProps) {
  const inside = (
    <>
      <p className="text-fg-2">{label}</p>
      <p className="mt-1 text-number">{number}</p>
      {children && <div className="mt-2 text-xs text-fg-2">{children}</div>}
    </>
  );
  if (!to) return <Card>{inside}</Card>;
  return (
    <PageLink to={to} className="block min-w-0 rounded-card bg-bg-2 p-4 transition-colors hover:bg-bg-3">
      {inside}
    </PageLink>
  );
}
