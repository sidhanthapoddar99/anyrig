import type { Refusal } from "@/lib/api";
import { Callout } from "./callout";

interface Props {
  /** What is not known because of it. */
  head: string;
  /** Each account, or a part of one, with its reason. */
  troubles: [string, Refusal][];
}

/**
 * Which accounts have no answer and why: one box for each kind of reason. What a provider cannot do is no mistake of the
 * person, so it is a quiet note.
 */
export function AccountTroubles({ head, troubles }: Props) {
  const causes = [...new Set(troubles.map(([, why]) => why.cause))];
  return causes.map((cause) => {
    const its = troubles.filter(([, why]) => why.cause === cause);
    const fixes = [...new Set(its.map(([, why]) => why.fix))];
    return (
      <Callout key={cause} tone={cause === "unsupported" ? "plain" : "bad"} title={head}>
        {its.map(([account, why]) => (
          <p key={account}>
            <span className="text-fg-1">{account}</span>: {why.message}
          </p>
        ))}
        {fixes.map((fix) => (
          <p key={fix} className="mt-1">
            {fix}
          </p>
        ))}
      </Callout>
    );
  });
}
