import { Asked } from "@/components/asked";
import { Callout } from "@/components/callout";
import { CopyText } from "@/components/copy-text";
import { Part } from "@/components/page";
import type { OwnServer, Trouble } from "@/lib/api";
import type { Look } from "@/lib/hooks/use-look";
import { OWN_SAYS } from "@/lib/own-state";

interface Props {
  servers: OwnServer[];
  look: Look<Trouble[]>;
}

/**
 * When the servers were asked, and what each one needs from a person. The page confirms no host key. It names the
 * command, because somebody has to compare the key on the server itself.
 */
export function Answers({ servers, look }: Props) {
  const next = servers.flatMap((server) => (server.next === null ? [] : [{ ...server, next: server.next }]));
  return (
    <Part title="Do they answer?">
      <Asked look={look} asking="Asking each of your servers how it is." />
      {look.said?.map(({ name, why }) => (
        <Callout key={`${name} ${why.message}`} tone="warn" title={name}>
          <p className="text-fg-1">{why.message}</p>
          <p>{why.fix}</p>
        </Callout>
      ))}
      {next.map((server) => (
        <Callout key={server.name} tone={OWN_SAYS[server.state].tone} title={`${server.name}: ${OWN_SAYS[server.state].word}`}>
          <CopyText text={server.next} what="the command" />
        </Callout>
      ))}
    </Part>
  );
}
