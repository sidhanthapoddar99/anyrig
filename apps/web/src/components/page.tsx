import { cva, type VariantProps } from "class-variance-authority";
import type { ReactNode } from "react";
import { useTitle } from "@/lib/hooks/use-title";

const look = cva("w-full min-w-0 px-4 py-6 sm:px-6", {
  variants: {
    width: {
      full: "",
      overview: "mx-auto max-w-overview",
      settings: "mx-auto max-w-settings",
    },
  },
  defaultVariants: { width: "full" },
});

interface Props extends VariantProps<typeof look> {
  title: string;
  /** The question the page answers, or a line about it. */
  question?: ReactNode;
  /** A mark behind the title. */
  mark?: ReactNode;
  /** The buttons for what the page is about, at the right. */
  side?: ReactNode;
  children: ReactNode;
}

/** A page with its title. The browser's tab gets the same name. */
export function Page({ title, question, mark, side, width, children }: Props) {
  useTitle(title);
  return (
    <div className={look({ width })}>
      <header className="mb-6">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <h1 className="min-w-0 text-title wrap-anywhere">{title}</h1>
          {mark}
          {side && <div className="ml-auto">{side}</div>}
        </div>
        {question && <p className="mt-1 text-fg-2">{question}</p>}
      </header>
      {/* What stands on the page goes by its width, not by the window's. */}
      <div className="@container flex flex-col gap-8">{children}</div>
    </div>
  );
}

/** A part of a page with a title of its own. */
export function Part({ title, side, children }: { title: string; side?: ReactNode; children: ReactNode }) {
  return (
    <section className="flex min-w-0 flex-col gap-3">
      <div className="flex min-h-7 items-center justify-between gap-4">
        <h2 className="text-heading">{title}</h2>
        {side}
      </div>
      {children}
    </section>
  );
}
