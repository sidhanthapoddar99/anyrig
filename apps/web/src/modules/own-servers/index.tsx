import { HardDrive } from "lucide-react";
import { ConfigProblem } from "@/components/config-problem";
import { CopyText } from "@/components/copy-text";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { Page, Part } from "@/components/page";
import type { Snapshot } from "@/lib/api";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { price } from "@/lib/money";
import type { PageProps } from "@/lib/page-props";

const LINES = `[servers.homelab]
ssh = "homelab"
description = "Workstation in the office"
usd_per_hour = "0.12"`;

const COLUMNS: Column<Snapshot["own_servers"][number]>[] = [
  { head: "Name", cell: (server) => server.name },
  { head: "ssh host", cell: (server) => <span className="font-mono text-xs">{server.ssh}</span> },
  { head: "Description", cell: (server) => server.description || "none" },
  { head: "Per hour", number: true, cell: (server) => (server.price_per_hour === null ? "free" : price(server.price_per_hour)) },
];

/** The person's own machines in config.toml, and how to add one. */
export function OwnServers({ page }: PageProps) {
  const { own_servers: servers, settings } = useSnapshot();
  const unknown = useConfigProblems().length > 0;
  return (
    <Page title={page.title} question={page.question} width="overview">
      <ConfigProblem />
      {unknown ? null : servers.length > 0 ? (
        <DataTable label="Own servers" columns={COLUMNS} rows={servers} rowId={(server) => server.name} needs="little" />
      ) : (
        <Empty icon={HardDrive} title="No server of your own yet">
          Add one with the lines below, and it shows here at once.
        </Empty>
      )}
      <Part title="Add a server">
        <p className="text-fg-2">
          Put these lines into <code className="font-mono text-xs wrap-anywhere">{settings.file}</code> and change them to
          fit. The host is a name from your own ssh settings, which anyrig never changes. The description and the price can be
          left out. anyrig never starts or ends a server of your own.
        </p>
        <CopyText text={LINES} what="the lines" />
      </Part>
    </Page>
  );
}
