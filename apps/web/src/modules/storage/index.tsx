import { Archive, Camera, HardDrive, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Badge } from "@/components/badge";
import { Callout } from "@/components/callout";
import { CopyText } from "@/components/copy-text";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { Jobs } from "@/components/list/jobs";
import { Distance, Moment } from "@/components/moment";
import { Page, Part } from "@/components/page";
import type { Kept } from "@/lib/api";
import { useProviderTitle, useSnapshot } from "@/lib/hooks/use-snapshot";
import { KEPT_SAYS, sizeOf } from "@/lib/kept-state";
import { money } from "@/lib/money";
import type { PageProps } from "@/lib/page-props";
import { Acts, MakeBucket } from "./acts";

const Dated = ({ one }: { one: Kept }) => {
  if (!one.open) return <Moment at={one.gone_at} />;
  const tone = one.is_past ? "text-bad" : one.is_soon ? "text-warn" : undefined;
  return (
    <>
      <span className={tone}>
        <Distance at={one.delete_on} />
      </span>
      <span className="block text-xs text-fg-2">{one.goes_at_its_date ? "deleted then" : "stays until you delete it"}</span>
    </>
  );
};

/** What only one of the three kinds has. */
function useOwn(what: Kept["what"]): Column<Kept> {
  const { servers } = useSnapshot();
  switch (what) {
    case "bucket":
      return { head: "For", cell: (one) => one.use_for ?? "not known" };
    case "snapshot":
      return {
        head: "Of server",
        cell: (one) => servers.find((server) => server.id === one.of)?.name ?? one.of ?? "not known",
      };
    case "image":
      return {
        head: "Tried",
        cell: (one) =>
          one.built === null ? (
            "no recipe"
          ) : (
            <Badge tone={one.built.is_tried ? "good" : "warn"}>{one.built.is_tried ? "tried" : "not tried"}</Badge>
          ),
      };
  }
}

function List({ label, what, rows }: { label: string; what: Kept["what"]; rows: Kept[] }) {
  const title = useProviderTitle();
  const own = useOwn(what);
  const columns: Column<Kept>[] = [
    {
      head: "Name",
      cell: (one) => (
        <>
          {one.name}
          <span className="block font-mono text-xs text-fg-2">{one.id}</span>
        </>
      ),
    },
    { head: "State", cell: ({ state }) => <Badge tone={KEPT_SAYS[state].tone}>{KEPT_SAYS[state].word}</Badge> },
    { head: "Size", number: true, cell: sizeOf },
    {
      head: "Costs per month",
      number: true,
      cell: (one) => (
        <>
          {money(one.per_month)}
          <span className="block text-xs text-fg-2">{money(one.cost_so_far)} so far</span>
        </>
      ),
    },
    { head: rows.some((one) => one.open) ? "Date" : "Gone", cell: (one) => <Dated one={one} /> },
    own,
    {
      head: "Account",
      cell: (one) => (
        <>
          {one.account ?? one.profile}
          <span className="block text-xs text-fg-2">
            {title(one.provider)}, {one.region}
          </span>
        </>
      ),
    },
    { head: "Made", cell: (one) => <Moment at={one.created_at} /> },
    { head: "Change", cell: (one) => <Acts one={one} /> },
  ];
  return <DataTable label={label} columns={columns} rows={rows} rowId={(one) => one.id} needs="most" />;
}

interface KindProps extends PageProps {
  what: Kept["what"];
  icon: LucideIcon;
  none: string;
  /** The command that makes one. */
  command: string;
  says: string;
  side?: ReactNode;
}

function Kind({ page, what, icon, none, command, says, side }: KindProps) {
  const { kept, spending } = useSnapshot();
  const its = kept.filter((one) => one.what === what);
  const open = its.filter((one) => one.open);
  const gone = its.filter((one) => !one.open);
  const together = open.reduce((sum, one) => sum + one.per_month, 0);
  return (
    <Page title={page.title} question={page.question} side={side}>
      {spending.kept_at_least && (
        <Callout tone="warn" title="Something that is kept is in no list here">
          Its record cannot be read, so nobody can tell what it costs. The overview names it.
        </Callout>
      )}
      {open.length > 0 ? (
        <div className="flex flex-col gap-3">
          <p className="text-fg-2">{money(together)} a month together.</p>
          <List label={page.title} what={what} rows={open} />
        </div>
      ) : (
        !spending.kept_at_least && (
          <Empty icon={icon} title={none} action={<CopyText text={command} what="the command" />}>
            {says}
          </Empty>
        )
      )}
      <Jobs />
      {gone.length > 0 && (
        <Part title="Gone">
          <List label="Gone" what={what} rows={gone} />
        </Part>
      )}
    </Page>
  );
}

export const Buckets = ({ page }: PageProps) => (
  <Kind
    page={page}
    what="bucket"
    icon={Archive}
    none="anyrig keeps no bucket"
    command="anyrig bucket make NAME"
    says="Data and results that stay when their server ends. Only your account can read them."
    side={<MakeBucket />}
  />
);

export const Snapshots = ({ page }: PageProps) => (
  <Kind
    page={page}
    what="snapshot"
    icon={Camera}
    none="anyrig keeps no snapshot"
    command="anyrig snapshot make SERVER"
    says="A copy of a server's whole disk. A new server starts from it with everything in place."
  />
);

export const MachineImages = ({ page }: PageProps) => (
  <Kind
    page={page}
    what="image"
    icon={HardDrive}
    none="anyrig keeps no image"
    command="anyrig image build NAME"
    says="A disk with your tools inside, built from a recipe under [images] in config.toml."
  />
);
