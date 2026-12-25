import { Callout } from "@/components/callout";
import { Button } from "@/components/ui/button";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { useConnection } from "@/lib/stores/connection";

/** Says that anyrig was updated while this page was open. The service does nothing for such a page any more. */
export function OtherVersion() {
  const { otherVersion } = useConnection();
  const { computer } = useSnapshot();
  if (!otherVersion) return null;
  return (
    <div role="status" className="px-4 pt-4 sm:px-6">
      <Callout tone="warn" title={`anyrig ${computer.version} runs now, and this page is from another version`}>
        <p>It can show the numbers, and it can change nothing until it is loaded again.</p>
        <Button className="mt-2" onClick={() => location.reload()}>
          Reload the page
        </Button>
      </Callout>
    </div>
  );
}
