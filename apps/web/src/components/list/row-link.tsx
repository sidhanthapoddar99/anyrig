import { PageLink } from "@/components/page-link";
import type { ReactNode } from "react";

/** The name in a row of a list. The whole row leads where it leads. */
export const RowLink = ({ to, onClick, children }: { to: string; onClick?: () => void; children: ReactNode }) => (
  <PageLink to={to} onClick={onClick} className="after:absolute after:inset-0 hover:underline">
    {children}
  </PageLink>
);
