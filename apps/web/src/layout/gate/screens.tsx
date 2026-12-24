import type { ReactNode } from "react";
import { Callout } from "@/components/callout";
import { CopyText } from "@/components/copy-text";
import { Logo } from "@/components/logo";
import { Button } from "@/components/ui/button";
import type { ServiceError } from "@/lib/api";
import { useTitle } from "@/lib/hooks/use-title";

const START = "anyrig serve";

function Middle({ title, children }: { title: string; children: ReactNode }) {
  useTitle(title);
  return (
    <main className="mx-auto flex min-h-dvh max-w-sm flex-col items-center justify-center gap-5 px-4 py-12 text-center">
      <Logo className="size-20" />
      <h1 className="text-title">{title}</h1>
      {children}
    </main>
  );
}

/** Most answers take no time at all, so the word shows only when one does. */
export const Loading = () => (
  <main className="flex min-h-dvh flex-col items-center justify-center gap-5" aria-busy>
    <Logo className="size-20 motion-safe:animate-pulse" />
    <p className="text-fg-2" role="status">
      Loading
    </p>
  </main>
);

export function SignedOut({ why }: { why: ServiceError | null }) {
  return (
    <Middle title="Sign in to anyrig">
      {why && (
        <div role="alert" className="w-full text-left">
          <Callout tone="warn" title={why.message}>
            {/* The service's own fix is the command below. */}
            {why.cause === "not-kept" && why.fix}
          </Callout>
        </div>
      )}
      <p className="text-fg-2">Run this command in a terminal on this computer, and open the link it prints. The link works once.</p>
      <CopyText text={START} what="the command" className="w-full" />
    </Middle>
  );
}

const RELOAD = "Reload the page";

const TITLES: Record<string, string> = {
  "no-answer": "anyrig is not running",
  "newer-schema": "This page is too old",
  "older-schema": "This page is too new",
};

/** The service gives nothing that can be shown. It keeps being asked, so this goes away by itself. */
export function Stopped({ error }: { error: ServiceError }) {
  const gone = error.cause === "no-answer";
  return (
    <Middle title={TITLES[error.cause] ?? "anyrig cannot show this"}>
      <div role="alert" className="wrap-anywhere">
        <p>{error.message}</p>
        {/* The button says it already. */}
        {error.fix !== RELOAD && (
          <p className="mt-1 text-fg-2">
            {gone ? "Start it with this command. This page goes on by itself once it answers." : error.fix}
          </p>
        )}
      </div>
      {gone ? (
        <CopyText text={START} what="the command" className="w-full" />
      ) : (
        <Button look="main" onClick={() => location.reload()}>
          {RELOAD}
        </Button>
      )}
    </Middle>
  );
}
