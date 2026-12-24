import { CircleCheck } from "lucide-react";
import { Problem } from "@/components/callout";
import { Empty } from "@/components/empty";
import { Page } from "@/components/page";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";

/** What needs a person, each with its fix. */
export function Problems({ page }: PageProps) {
  const { problems } = useSnapshot();
  return (
    <Page title={page.title} question={page.question} width="overview">
      {problems.length > 0 ? (
        <div className="flex flex-col gap-3">
          {problems.map((problem) => (
            <Problem key={problem.message} problem={problem} />
          ))}
        </div>
      ) : (
        <Empty icon={CircleCheck} title="Nothing is wrong">
          The settings can be read, so can the records, and every open server has an end.
        </Empty>
      )}
    </Page>
  );
}
