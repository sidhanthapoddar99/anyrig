import { HardDrive } from "lucide-react";
import { ConfigProblem } from "@/components/config-problem";
import { CopyText } from "@/components/copy-text";
import { Empty } from "@/components/empty";
import { Page, Part } from "@/components/page";
import { checkOwnServers } from "@/lib/api";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useLook } from "@/lib/hooks/use-look";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { Answers } from "./components/answers";
import { List } from "./components/list";

const LINES = `[servers.homelab]
ssh = "sid@192.168.1.20"
key = "~/.ssh/id_ed25519"
description = "Workstation in the office"
usd_per_hour = "0.12"`;

const ADD = "anyrig server add homelab sid@192.168.1.20 --key ~/.ssh/id_ed25519";

/** The person's own machines, how each one is, and how to add one. */
export function OwnServers({ page }: PageProps) {
  const { own_servers: servers, settings } = useSnapshot();
  const look = useLook(["own-servers"], checkOwnServers, servers.length > 0);
  const unknown = useConfigProblems().length > 0;
  return (
    <Page title={page.title} question={page.question} width="overview">
      <ConfigProblem />
      {unknown ? null : servers.length > 0 ? (
        <List servers={servers} />
      ) : (
        <Empty icon={HardDrive} title="No server of your own yet">
          Add one with the command below, and it shows here at once.
        </Empty>
      )}
      {servers.length > 0 && <Answers servers={servers} look={look} />}
      <Part title="Add a server">
        <p className="text-fg-2">
          The command shows the host key of the server and asks whether it is the right one. The address is user@host, and
          never a name from your own ssh settings, because anyrig neither reads nor changes those. Only ssh opens the key.
        </p>
        <CopyText text={ADD} what="the command" />
        <p className="text-fg-2">
          Or put these lines into <code className="font-mono text-xs wrap-anywhere">{settings.file}</code> and confirm the
          host key once with <code className="font-mono text-xs">anyrig server confirm homelab</code>. The key, the description
          and the price can be left out. anyrig never starts or ends a server of your own.
        </p>
        <CopyText text={LINES} what="the lines" />
      </Part>
    </Page>
  );
}
