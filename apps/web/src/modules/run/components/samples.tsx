import { useState } from "react";
import { OverTime } from "@/components/chart/over-time";
import { CopyText } from "@/components/copy-text";
import { Facts } from "@/components/facts";
import { Refusal } from "@/components/refusal";
import type { Sampled } from "@/lib/api";
import { useSamples } from "@/lib/hooks/use-samples";
import { figuresOf, MEASURES, rhythm, secondsOf, topOf, unseen } from "@/lib/measure";

/** What a server did while a command ran on it: a chart for each number, all over the same time. */
export function Samples({ id, hasEnded }: { id: string; hasEnded: boolean }) {
  const { all, wrong } = useSamples(id, hasEnded);
  return (
    <>
      {wrong && <Refusal why={wrong} />}
      {all ? <Charts all={all} /> : !wrong && <p className="text-fg-2">Reading its samples.</p>}
    </>
  );
}

function Charts({ all }: { all: Sampled }) {
  const [at, setAt] = useState<number | null>(null);
  if (!all.summary) return <p className="text-fg-2">The first sample is not here yet.</p>;
  const missed = unseen(all);
  const long = secondsOf(all);
  const gaps = all.gaps.map(({ after_second, seconds }) => ({ from: after_second, to: after_second + seconds }));
  return (
    <>
      <Facts
        facts={[
          ["Samples", rhythm(all)],
          ["Nobody saw", missed && `${missed}. The charts are hatched there`],
          ["All of them", <CopyText key="all" text={`anyrig samples ${all.run} --csv`} what="the command that writes them as a table" />],
        ]}
      />
      {all.not_known.map((what) => (
        <p key={what} className="text-sm text-fg-2">
          Not known: {what}
        </p>
      ))}
      <div className="grid gap-4 @3xl:grid-cols-2">
        {MEASURES.map((measure) => {
          const figures = figuresOf(measure, all);
          if (!figures) return null;
          const spans = all.samples.flatMap((one) => {
            const value = one[measure.value];
            return value === null ? [] : [{ from: Math.max(0, one.second - one.seen_seconds), to: one.second, value }];
          });
          return (
            <OverTime
              key={measure.is}
              title={measure.title}
              limit={measure.limit(all)}
              figures={`average ${figures[0]}, highest ${figures[1]}`}
              spans={spans}
              gaps={gaps}
              top={topOf(measure, all)}
              text={measure.text}
              long={long}
              at={at}
              onAt={setAt}
            />
          );
        })}
      </div>
    </>
  );
}
