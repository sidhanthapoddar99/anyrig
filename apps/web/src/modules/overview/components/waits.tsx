import { PageLink } from "@/components/page-link";
import { useSnapshot } from "@/lib/hooks/use-snapshot";

/** What the servers cost that a pool keeps ready and nobody has taken yet. */
export function Waits() {
  const { waiting } = useSnapshot();
  return waiting.map((one) => (
    <p key={one.pool} className="text-fg-2">
      {one.text}.{" "}
      <PageLink to="/servers/pools" className="text-fg-1 underline underline-offset-2">
        See the pools
      </PageLink>
    </p>
  ));
}
