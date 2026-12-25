import { PageLink } from "@/components/page-link";
import { Badge } from "@/components/badge";
import { CopyText } from "@/components/copy-text";
import { Facts } from "@/components/facts";
import { Moment } from "@/components/moment";
import { NoSuch } from "@/components/no-such";
import { Page, Part } from "@/components/page";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { money } from "@/lib/money";
import { commandLine, endOf, goesOn, runSays, thereNow } from "@/lib/run-state";
import { Samples } from "./components/samples";
import { Used } from "./components/used";

/** Everything about one command. */
export function RunPage({ id }: { id: string }) {
  const snapshot = useSnapshot();
  const { runs, servers } = snapshot;
  const run = runs.find((one) => one.id === id);
  if (!run) return <NoSuch what="command" listed="/runs/commands" />;
  const server = servers.find((one) => one.id === run.server);
  const isThere = thereNow(snapshot).has(run.server);
  const [says, end] = [runSays(run, isThere), endOf(run)];
  return (
    <Page
      title={run.name}
      question="What ran, and how did it end?"
      mark={<Badge tone={says.tone}>{says.is}</Badge>}
      width="overview"
    >
      <Part title="Command">
        <CopyText text={commandLine(run.command)} what="the command" />
      </Part>
      <Part title="How it went">
        <Facts
          facts={[
            ["Result", says.more ?? says.is],
            ["Exit code", run.exit_code ?? "not known"],
            ["Started", <Moment key="started" at={run.started_at} />],
            ["Ended", end ? <Moment key="ended" at={end.at} /> : says.is === "Running" ? "Not yet" : "not known"],
            ["Took", end && end.took],
            [
              "Server",
              server ? (
                <PageLink key="server" to={`/server/${server.id}`} className="underline underline-offset-2">
                  {server.name}
                </PageLink>
              ) : (
                (run.server_name ?? "not known")
              ),
            ],
            ["Its limit", run.ends_at && !run.ended_at ? <Moment key="limit" at={run.ends_at} /> : null],
            // No provider bills it, so it is in no total.
            ["Own cost", run.provider === "own" ? (run.cost === null ? "not known" : money(run.cost)) : null],
            ["Folder on the server", run.folder ?? "The user's home"],
            ["Project", run.project ?? "No project"],
            ["Record", <span key="record" className="font-mono text-xs">{run.id}</span>],
          ]}
        />
      </Part>
      {run.is_sampled && (
        <Part title="What its server did">
          <Samples id={run.id} hasEnded={!goesOn(run, isThere)} />
        </Part>
      )}
      {run.ended_at && <Used id={run.id} />}
      <Part title="What it printed">
        {run.stdout && run.stderr ? (
          <Facts
            facts={[
              ["Output", <CopyText key="output" text={run.stdout} what="the path of its output" />],
              ["Errors", <CopyText key="errors" text={run.stderr} what="the path of its errors" />],
            ]}
          />
        ) : (
          <p className="text-sm text-fg-2">It is not kept on this computer.</p>
        )}
      </Part>
    </Page>
  );
}
