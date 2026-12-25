import { Callout } from "@/components/callout";
import type { AskedAccount } from "@/lib/api";

/** Which accounts gave no answer, or an old one. A list without them would look as if they had nothing. */
export const UnknownAccounts = ({ asked, what }: { asked: AskedAccount[]; what: string }) => (
  <div className="flex flex-col gap-2 empty:hidden">
    {asked.map(({ account, problem, old }) => {
      if (problem) {
        return (
          <Callout key={account} tone="bad" title={`The ${what} of ${account} are not known. ${problem.message}`}>
            {problem.fix}
          </Callout>
        );
      }
      return old ? (
        <p key={account} className="text-warn">
          {account}: {old}
        </p>
      ) : null;
    })}
  </div>
);
