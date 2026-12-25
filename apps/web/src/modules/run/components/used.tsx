import { CopyText } from "@/components/copy-text";
import { Facts } from "@/components/facts";
import { Looked } from "@/components/looked";
import { Part } from "@/components/page";
import { useRunUse } from "@/lib/hooks/use-kept";
import { unbroken } from "@/lib/time";

/** What a command used, and which machine would have done. The prices come only when a person asks for them. */
export function Used({ id }: { id: string }) {
  const look = useRunUse(id);
  const { advice = null, facts = [], no_prices = null } = look.said ?? {};
  return (
    <Part title="What it used">
      {advice && <p>{unbroken(advice.text)}</p>}
      {advice?.need && !advice.offer && <CopyText text={`anyrig types --need ${advice.need}`} what="the command that lists what fits" />}
      {(advice?.need || look.asks || look.wrong) && (
        <Looked look={look} act="Ask today's prices" asking={look.said ? "Asking the provider for its prices." : "Reading what it used."}>
          {no_prices ?? undefined}
        </Looked>
      )}
      {facts.length > 0 && <Facts facts={facts.map(({ name, value }) => [name, unbroken(value)])} />}
    </Part>
  );
}
