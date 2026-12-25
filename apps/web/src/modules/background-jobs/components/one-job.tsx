import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { CopyText } from "@/components/copy-text";
import { Facts } from "@/components/facts";
import { Moment } from "@/components/moment";
import { Part } from "@/components/page";
import { Refusal } from "@/components/refusal";
import { Button } from "@/components/ui/button";
import { asServiceError, type BackgroundJob, backgroundJob, type JobShown } from "@/lib/api";
import { isOver } from "@/lib/background-state";
import { money } from "@/lib/money";
import { commandLine } from "@/lib/run-state";
import { size } from "@/lib/size";
import { ENDED } from "@/lib/taking";
import { Output } from "./output";
import { Stop } from "./stop";

interface Props {
  line: BackgroundJob;
  /** Called when the job was stopped. */
  onChange: () => void;
}

/** Everything about one job. */
export function OneJob({ line, onChange }: Props) {
  const [stops, setStops] = useState(false);
  const { data, error } = useQuery({
    queryKey: ["background", line.id, line.seen_at, line.state],
    queryFn: ({ signal }) => backgroundJob(line.id, signal),
  });
  return (
    <>
      <Part title={line.name}>
        {error && <Refusal why={asServiceError(error)} />}
        {data && <About shown={data} />}
        {!isOver(line) && line.is_ours && (
          <div className="mt-3">
            <Button onClick={() => setStops(true)}>Stop this job</Button>
          </div>
        )}
      </Part>
      <Output line={line} />
      {stops && (
        <Stop
          line={line}
          onNo={() => setStops(false)}
          onDone={() => {
            setStops(false);
            onChange();
          }}
        />
      )}
    </>
  );
}

const Lost = ({ lost }: Pick<JobShown, "lost">) => (
  <ul>
    {lost.map(({ ended_how, id, name }) => (
      <li key={id}>
        {name ?? id}, ended: {ENDED[ended_how ?? "not-known"]}
      </li>
    ))}
  </ul>
);

const CAME = { "not-yet": "not here yet", whole: "here", "not-there": "the job did not make it", never: "will not come" };

function About({ shown: { cost_so_far, line, job, lost, saves, server_ends_at } }: { shown: JobShown }) {
  const save = saves.find(({ state }) => state === "whole" || state === "changed");
  return (
    <div className="flex flex-col gap-3">
      {job.problem && <Refusal why={job.problem} />}
      <Facts
        facts={[
          ["Command", <CopyText key="command" text={commandLine(job.command)} what="the command" />],
          ["State", line.state_words],
          ["Exit code", line.exit_code ?? (isOver(line) ? "not known" : "not yet")],
          ["Folder on the server", job.runs_in],
          ["Servers before", lost.length > 0 ? <Lost key="lost" lost={lost} /> : null],
          ["Cost so far", cost_so_far === null ? "not known" : money(cost_so_far)],
          ["Server ends", server_ends_at && <Moment key="ends" at={server_ends_at} />],
          ["Ended", line.ended_at && <Moment key="ended" at={line.ended_at} />],
          ["Last seen", line.seen_at && <Moment key="seen" at={line.seen_at} />],
          ["Output here", `${size(job.out.here)} of ${size(job.out.there)}`],
          ["Errors here", `${size(job.err.here)} of ${size(job.err.there)}`],
          ["Not all of it", job.no_room],
          [
            "Files",
            job.pulls.length > 0 ? (
              <ul key="files">
                {job.pulls.map(({ came, from, to, why }) => (
                  <li key={to}>
                    {from}: {came === "whole" ? to : (why ?? CAME[came])}
                  </li>
                ))}
              </ul>
            ) : null,
          ],
          ["Last save", save ? <Moment key="save" at={save.made_at} /> : null],
          [
            "Bring that save here",
            save ? <CopyText key="fetch" text={`anyrig jobs fetch ${line.id}`} what="the command" /> : null,
          ],
          ["Saving works until", job.saves_until && <Moment key="until" at={job.saves_until} />],
          ["Server at the end", job.ends_server ? "Ends once all of it is here" : "Stays until its own end"],
        ]}
      />
    </div>
  );
}
