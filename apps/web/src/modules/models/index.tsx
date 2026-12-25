import { Bot } from "lucide-react";
import { Badge } from "@/components/badge";
import { CopyText } from "@/components/copy-text";
import { Empty } from "@/components/empty";
import { type Column, DataTable } from "@/components/list/data-table";
import { RowLink } from "@/components/list/row-link";
import { Distance } from "@/components/moment";
import { Page } from "@/components/page";
import { UnreadList } from "@/components/unread-list";
import { listModels, type Model } from "@/lib/api";
import { useFleets } from "@/lib/hooks/use-fleets";
import { MODEL_SAYS, requests } from "@/lib/fleets-state";
import { money } from "@/lib/money";
import type { PageProps } from "@/lib/page-props";

const START = "anyrig models start chat --vllm Qwen/Qwen3-8B --need gpus=1,gpu-mem=24G --for 4h --idle 1h";

/** Every served model of this computer, newest first. */
export function Models({ page }: PageProps) {
  const { said, wrong } = useFleets(["models"], listModels);
  return (
    <Page title={page.title} question={page.question}>
      <UnreadList wrong={wrong} problems={said?.problems} />
      {said && <All models={said.models} />}
    </Page>
  );
}

const COLUMNS: Column<Model>[] = [
  { head: "Model", cell: (one) => <RowLink to={`/model/${one.id}`}>{one.name}</RowLink> },
  { head: "State", cell: ({ state }) => <Badge tone={MODEL_SAYS[state].tone}>{MODEL_SAYS[state].word}</Badge> },
  { head: "Server", cell: (one) => one.server_name ?? "none" },
  { head: "Address", cell: (one) => (one.address === null ? "none yet" : one.is_reachable ? one.address : "closed") },
  { head: "Requests", cell: requests },
  { head: "Cost so far", number: true, cell: (one) => (one.cost_so_far === null ? "not known" : money(one.cost_so_far)) },
  { head: "Ends", number: true, cell: (one) => (one.end ? <Distance at={one.end} /> : "over") },
];

export const All = ({ models }: { models: Model[] }) =>
  models.length > 0 ? (
    <DataTable label="Models" columns={COLUMNS} rows={models} rowId={(one) => one.id} needs="much" />
  ) : (
    <Empty icon={Bot} title="No model was served yet" action={<CopyText text={START} what="the command" />}>
      Keep a model on a rented GPU and reach it only from this computer. Start one in a terminal. It shows the price of an
      hour and of a day, and asks first.
    </Empty>
  );
