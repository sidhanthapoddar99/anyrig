import { PageLink } from "@/components/page-link";
import { Circle, CircleCheck } from "lucide-react";
import type { ReactNode } from "react";
import { Tag } from "@/components/badge";
import { buttonLook } from "@/components/ui/button";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useSnapshot } from "@/lib/hooks/use-snapshot";

interface StepProps {
  done?: boolean;
  title: string;
  children: ReactNode;
  action: ReactNode;
}

function Step({ done = false, title, children, action }: StepProps) {
  const Icon = done ? CircleCheck : Circle;
  return (
    <li className="flex flex-wrap items-center gap-x-4 gap-y-3 rounded-card bg-bg-2 p-4">
      <Icon className={done ? "size-5 text-good" : "size-5 text-fg-2"} aria-hidden />
      <div className="min-w-0 flex-1 basis-60">
        <p>
          {title}
          {done && <span className="text-fg-2"> (done)</span>}
        </p>
        <p className="text-fg-2">{children}</p>
      </div>
      {action}
    </li>
  );
}

/** What to do on a computer where nothing has run yet. */
export function FirstSteps() {
  const { accounts, limits } = useSnapshot();
  const unknown = useConfigProblems().length > 0;
  const capped = limits.some((limit) => limit.account === null && limit.cap !== null);
  return (
    <section>
      <h2 className="text-heading">First steps</h2>
      <p className="mt-1 mb-3 text-fg-2">
        Nothing has run on this computer yet.
        {unknown && " Which steps are done is not known until config.toml can be read."}
      </p>
      <ol className="flex flex-col gap-3">
        <Step
          done={accounts.length > 0}
          title="Name an account"
          action={
            <PageLink to="/accounts/cloud" className={buttonLook()}>
              Show me how
            </PageLink>
          }
        >
          anyrig uses the login that your provider's own tool already has. It never keeps one.
        </Step>
        <Step
          done={capped}
          title="Set a cap"
          action={
            <PageLink to="/settings/limits" className={buttonLook()}>
              Set a cap
            </PageLink>
          }
        >
          The most you spend in a day and in a month. A start that could pass it is refused.
        </Step>
        <Step
          title="Start a server"
          action={
            <PageLink to="/servers/start" className={buttonLook()}>
              See what comes
              <Tag>Soon</Tag>
            </PageLink>
          }
        >
          Choose a machine, see its price, and say when it ends. This is not built yet.
        </Step>
      </ol>
    </section>
  );
}
