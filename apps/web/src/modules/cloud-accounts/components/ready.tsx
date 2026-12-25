import { Asked } from "@/components/asked";
import { Badge } from "@/components/badge";
import { Callout } from "@/components/callout";
import { CopyText } from "@/components/copy-text";
import { Part } from "@/components/page";
import type { Checked } from "@/lib/api";
import type { Look } from "@/lib/hooks/use-look";
import { ACCOUNT_SAYS } from "@/lib/looks";

type Checks = Look<Checked[]>;

/** Whether an account can start a server, as its provider said last. */
export function State({ account, look }: { account: string; look: Checks }) {
  const its = look.said?.find((one) => one.account === account);
  if (!its && look.asks) return <span className="text-fg-2">asking…</span>;
  const { word, tone } = ACCOUNT_SAYS[its?.state ?? "not-asked"];
  return <Badge tone={tone}>{word}</Badge>;
}

/** What each provider said about the login, and what is missing before a server can start, with the way to fix it. */
export const Ready = ({ look }: { look: Checks }) => (
  <Part title="Can they start a server?">
    <Asked look={look} asking="Asking each provider about your login." />
    {look.said?.map((one) => <Login key={one.account} one={one} />)}
  </Part>
);

export function Login({ one }: { one: Checked }) {
  const { word, tone } = ACCOUNT_SAYS[one.state];
  return (
    <Callout tone={tone} title={`${one.account}: ${word}`}>
      <p>{one.account_id === null ? "Its account ID is not known." : `The login opens account ${one.account_id}.`}</p>
      {one.asked_about !== null && <p>It was asked about a {one.asked_about}, and nothing was started.</p>}
      {one.missing.length > 0 && (
        <ul className="mt-2 flex flex-col gap-2">
          {one.missing.map(({ message, fix }) => (
            <li key={message}>
              <p className="text-fg-1">{message}</p>
              <p>{fix}</p>
            </li>
          ))}
        </ul>
      )}
      {one.sign_in && <CopyText text={one.sign_in} what="the command that signs in" className="mt-2" />}
    </Callout>
  );
}
