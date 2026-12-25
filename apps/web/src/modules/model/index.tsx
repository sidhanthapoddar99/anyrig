import { useState } from "react";
import { EndingWhole } from "@/components/act/ending-whole";
import { Badge } from "@/components/badge";
import { Callout } from "@/components/callout";
import { CopyText } from "@/components/copy-text";
import { Facts } from "@/components/facts";
import { type Column, DataTable } from "@/components/list/data-table";
import { Moment } from "@/components/moment";
import { NoSuch } from "@/components/no-such";
import { Page, Part } from "@/components/page";
import { PageLink } from "@/components/page-link";
import { Button } from "@/components/ui/button";
import { UnreadList } from "@/components/unread-list";
import { endModel, type Model, type Numbers, showModel } from "@/lib/api";
import { useFleets } from "@/lib/hooks/use-fleets";
import { MODEL_SAYS, requests } from "@/lib/fleets-state";
import { money, price } from "@/lib/money";
import { length } from "@/lib/time";

/** Everything about one served model. */
export function ModelPage({ id }: { id: string }) {
  const { said, wrong } = useFleets(["model", id], (signal) => showModel(id, signal));
  if (said) return <One model={said.model} />;
  if (wrong?.cause === "not-found") return <NoSuch what="model" listed="/servers/models" />;
  return (
    <Page title="Model" width="overview">
      <UnreadList wrong={wrong} />
    </Page>
  );
}

const known = (micros: number | null, say: (micros: number) => string) => (micros === null ? "not known" : say(micros));
const full = (part: number | null) => (part === null ? "not known" : `${Math.round(part * 100)}% full`);
const words = ({ runs }: Model) => [...(runs.kind === "image" ? [runs.name] : []), ...runs.words].join(" ");

/** Where a program of this computer finds it, and whether that way is open now. */
const Reach = ({ model, isOpen }: { model: Model; isOpen: boolean }) => (
  <Part title="Reach it">
    {model.address ? (
      <>
        <CopyText text={model.address} what="its address" />
        {model.is_reachable ? (
          <p className="text-fg-2">It leads to the model from this computer, and from no other one.</p>
        ) : (
          <p className="text-fg-2">
            The way to it is closed now, and that says nothing about the model. The service opens it again by itself.
          </p>
        )}
        {model.key_file && <CopyText text={`anyrig models show ${model.name} --key`} what="the command for its key" />}
      </>
    ) : (
      <p className="text-fg-2">{isOpen ? "It has an address once it answers." : "It is gone, and its address with it."}</p>
    )}
  </Part>
);

export function One({ model }: { model: Model }) {
  const says = MODEL_SAYS[model.state];
  const isOpen = !["ending", "gone"].includes(model.state);
  const rented = !model.on_existing_server;
  return (
    <Page
      title={model.name}
      question="Does it answer, and what does it cost?"
      mark={<Badge tone={says.tone}>{says.word}</Badge>}
      side={isOpen && <End model={model} />}
      width="overview"
    >
      {model.why && <Callout tone={model.state === "loading" ? "info" : "warn"} title={model.why} />}
      {model.warnings.map((warning) => (
        <Callout key={warning} tone="warn" title={warning} />
      ))}
      <Reach model={model} isOpen={isOpen} />
      <Part title="How it stands">
        <Facts
          facts={[
            ["Requests", requests(model)],
            ["Memory for them", model.now ? full(model.now.cache) : null],
            ["Tokens so far", model.tokens === null ? "not known" : model.tokens.toLocaleString("en")],
            ["Last answer", <Moment key="answered" at={model.answered_at} unknown="none yet" />],
            ["Started again", model.restarts > 0 ? `${model.restarts} times` : null],
            ["Cost so far", rented ? known(model.cost_so_far, money) : "It runs on a server that was there before"],
            ["A million tokens", model.price_per_million_tokens === null ? null : money(model.price_per_million_tokens)],
            ["Price", model.price_per_hour === null ? null : `${price(model.price_per_hour)} an hour`],
            ["A whole day costs", model.price_per_day === null ? null : money(model.price_per_day)],
            ["Ends", model.end === null ? null : <Moment key="end" at={model.end} />],
            ["Without requests", model.idle_seconds === null ? null : `it ends after ${length(model.idle_seconds * 1000)}`],
          ]}
        />
      </Part>
      {model.samples.length > 0 && (
        <Part title="The last hour">
          <DataTable label="The last hour" columns={SAMPLES} rows={model.samples.toReversed()} rowId={(one) => one.at} />
        </Part>
      )}
      <Part title="What runs">
        <CopyText text={words(model)} what="what runs" />
        <Facts
          facts={[
            [
              "Server",
              model.server ? (
                <PageLink key="server" to={`/server/${model.server}`} className="underline underline-offset-2">
                  {model.server_name ?? model.server}
                </PageLink>
              ) : (
                "none"
              ),
            ],
            ["Image", model.runs.kind === "image" ? (model.runs.digest ?? "its exact version is not known yet") : null],
            ["Secrets", model.secrets.length > 0 ? model.secrets.join(", ") : null],
            ["Record", <span key="record" className="font-mono text-xs">{model.id}</span>],
          ]}
        />
      </Part>
      {model.job && (
        <Part title="What it printed">
          <CopyText text={`anyrig jobs output ${model.job}`} what="the command that shows it" />
        </Part>
      )}
    </Page>
  );
}

const said = (number: number | null) => number ?? "not known";

const SAMPLES: Column<Numbers>[] = [
  { head: "At", cell: (one) => <Moment at={one.at} /> },
  { head: "Requests", number: true, cell: (one) => said(one.running) },
  { head: "Waiting", number: true, cell: (one) => said(one.waiting) },
  { head: "Memory", number: true, cell: (one) => full(one.cache) },
  { head: "Prompt tokens", number: true, cell: (one) => said(one.prompt_tokens) },
  { head: "Answer tokens", number: true, cell: (one) => said(one.generation_tokens) },
];

function End({ model }: { model: Model }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button onClick={() => setOpen(true)}>End</Button>
      {open && (
        <EndingWhole
          title={`End model ${model.name}`}
          yes="End now"
          name={model.name}
          end={(typed) => endModel(model.id, typed)}
          onClose={() => setOpen(false)}
        >
          <p>
            {model.on_existing_server
              ? "This stops the model. Its server was there before, and stays."
              : "This ends the model and its server. What is on it is lost."}
          </p>
        </EndingWhole>
      )}
    </>
  );
}
