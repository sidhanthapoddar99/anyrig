import { PageLink } from "@/components/page-link";
import type { ReactNode } from "react";

/** The name in a row of a list. The whole row leads where it leads. */
export const RowLink = ({ to, children }: { to: string; children: ReactNode }) => (
  <PageLink to={to} className="after:absolute after:inset-0 hover:underline">
    {children}
  </PageLink>
);
