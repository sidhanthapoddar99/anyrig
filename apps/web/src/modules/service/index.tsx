import { Callout } from "@/components/callout";
import { CopyText } from "@/components/copy-text";
import { Facts } from "@/components/facts";
import { type Column, DataTable } from "@/components/list/data-table";
import { Distance, Moment } from "@/components/moment";
import { Page, Part } from "@/components/page";
import type { Work } from "@/lib/api";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { useNow } from "@/lib/stores/clock";
import { useConnection } from "@/lib/stores/connection";

/** When the work comes again. A moment that has passed means that it is at it. */
function Next({ at }: { at: string }) {
  return Date.parse(at) <= useNow() ? "now" : <Distance at={at} />;
}

const COLUMNS: Column<Work>[] = [
  { head: "Work", cell: (work) => work.title },
  { head: "Last done", cell: (work) => (work.last ? <Distance at={work.last} /> : "not yet") },
  { head: "Next", cell: (work) => (work.next ? <Next at={work.next} /> : "—") },
  { head: "Result", cell: (work) => <span className={work.is_well ? undefined : "text-bad"}>{work.says}</span> },
];

/** Whether it runs. The page may have come from the service itself, so without an answer nobody knows. */
function Standing({ runs, says, note }: { runs: boolean; says: string; note?: string | null }) {
  const { error } = useConnection();
  if (error) return <Callout tone="plain" title="Whether it runs is not known now">{ALWAYS}</Callout>;
  return (
    <Callout tone={runs ? "good" : note ? "warn" : "plain"} title={says}>
      {note ?? ALWAYS}
    </Callout>
  );
}

const ALWAYS = "Every server ends by itself, whether the service runs or not. It only looks sooner.";

/** Whether the background service runs, and what it does. */
export function Service({ page }: PageProps) {
  const { service } = useSnapshot();
  const { runs, says, note, work } = service;
  return (
    <Page title={page.title} question={page.question} width="overview">
      <Standing runs={runs} says={says} note={note} />
      <Part title="About it">
        <Facts
          facts={[
            ["Process", runs ? service.process : null],
            ["Version", runs ? service.version : null],
            ["Started", runs && service.started_at ? <Moment key="started" at={service.started_at} /> : null],
            ["Ended", !runs && service.ended_at ? <Moment key="ended" at={service.ended_at} /> : null],
            ["Web page", service.page],
            ["What it did", <span key="log" className="font-mono text-xs">{service.log}</span>],
          ]}
        />
      </Part>
      <Part title="What it works on">
        {work.length > 0 ? (
          <DataTable label="Work of the service" columns={COLUMNS} rows={work} rowId={(one) => one.title} needs="little" />
        ) : (
          <p className="text-fg-2">It has done nothing here yet.</p>
        )}
      </Part>
      <Part title={runs ? "Stop it" : "Start it"}>
        <p className="text-fg-2">
          It starts by itself with the first server, and stops when nothing is left to watch. In a terminal:
        </p>
        <CopyText text={runs ? "anyrig service stop" : "anyrig service start"} what="the command" />
      </Part>
    </Page>
  );
}
