import type { ReactNode } from "react";

/** A plain page with its content in the middle. */
export function PageLayout({ children }: { children: ReactNode }) {
  return <main className="flex min-h-screen flex-col items-center justify-center gap-4 p-6 text-center">{children}</main>;
}
