import { CopyText } from "@/components/copy-text";
import { Facts } from "@/components/facts";
import { Page, Part } from "@/components/page";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";

/** This computer, as other nodes will know it. */
export function ThisComputer({ page }: PageProps) {
  const { computer, settings } = useSnapshot();
  return (
    <Page title={page.title} question={page.question} width="overview">
      <Part title="Its ID">
        <CopyText text={computer.id} what="the ID" />
        <p className="text-fg-2">It is made from this computer's key, so it stays the same when the name or the address changes.</p>
      </Part>
      <Part title="About it">
        <Facts
          facts={[
            ["Name", computer.name],
            ["System", computer.system],
            ["Processor", computer.processor],
            ["anyrig", computer.version],
            ["Newer version", computer.newer && `${computer.newer}. Update with: anyrig update`],
            ["Home folder", <span key="home" className="font-mono text-xs">{computer.home}</span>],
            ["Settings file", <span key="file" className="font-mono text-xs">{settings.file}</span>],
          ]}
        />
      </Part>
      <p className="text-fg-2">It is connected to no other computer. Connecting comes in a later version.</p>
    </Page>
  );
}
