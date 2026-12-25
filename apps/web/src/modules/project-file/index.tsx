import { FileX } from "lucide-react";
import { Problem } from "@/components/callout";
import { CopyText } from "@/components/copy-text";
import { Empty } from "@/components/empty";
import { Facts } from "@/components/facts";
import { Page, Part } from "@/components/page";
import type { Project } from "@/lib/api";
import { useProjectProblems } from "@/lib/hooks/use-config-problems";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { price } from "@/lib/money";
import type { PageProps } from "@/lib/page-props";
import { labelsText } from "@/lib/project";
import { count } from "@/lib/utils";

const LINES = `name = "loom"            # every server from here belongs to it
providers = ["aws"]      # the only ones it may use
region = "us-east-1"     # the only one, may be left out

[caps]
day = 5                  # dollars in 24 hours, for this project
hours = 4                # the latest end of a server

[labels]
team = "red"             # on every server from here`;

/** What the project file in force allows, and what one can hold. */
export function ProjectFile({ page }: PageProps) {
  const { project } = useSnapshot();
  const wrong = useProjectProblems();
  return (
    <Page title={page.title} question={page.question} width="overview">
      {wrong.length > 0 ? (
        <div className="flex flex-col gap-3">
          {wrong.map((problem) => (
            <Problem key={problem.message} problem={problem} />
          ))}
          <p className="text-fg-2">Nothing starts from this folder until that is corrected. What runs can be ended.</p>
        </div>
      ) : project ? (
        <Part title="In force here">
          <InForce project={project} />
        </Part>
      ) : (
        <Empty icon={FileX} title="No project file">
          There is no anyrig.toml in the folder where you started anyrig, or above it. Your own settings alone count, and no
          program can start a server there.
        </Empty>
      )}
      <Part title="What it does">
        <ul className="flex list-disc flex-col gap-1 pl-5 text-fg-2">
          <li>It counts in its folder and in every folder below. It only ever allows less than your own settings.</li>
          <li>A program needs one before it can start a server, so that no project starts any without saying so.</li>
          <li>It never holds a login, an address or a command. anyrig refuses the file then.</li>
        </ul>
      </Part>
      <Part title="What can stand in anyrig.toml">
        <CopyText text={LINES} what="the lines" />
      </Part>
    </Page>
  );
}

const InForce = ({ project }: { project: Project }) => (
  <Facts
    facts={[
      ["The file", <code className="font-mono text-xs">{project.file}</code>],
      ["Project", project.name],
      [
        "Providers",
        project.providers.length === 0 ? "none, so nothing can start" : `only ${project.providers.join(" and ")}`,
      ],
      ["Region", project.region === null ? "any" : `only ${project.region}`],
      ["Image", project.image === null ? "a plain system" : `the newest ${project.image} of your own`],
      [
        "Dollars a day",
        project.day === null ? "only your own caps" : `at most ${price(project.day)} in 24 hours, for this project`,
      ],
      ["End", project.hours === null ? "only your own longest time" : `within ${count(project.hours, "hour")}`],
      ["Labels", labelsText(project) ?? "none"],
    ]}
  />
);
