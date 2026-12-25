import { Callout, Problem } from "@/components/callout";
import { PageLink } from "@/components/page-link";
import { useProjectProblems } from "@/lib/hooks/use-config-problems";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { projectText } from "@/lib/project";
import { unbroken } from "@/lib/time";

/** The project file that narrows a start from here, or what is wrong with it. */
export function InForce() {
  const { project } = useSnapshot();
  const wrong = useProjectProblems();
  if (wrong.length > 0) return wrong.map((problem) => <Problem key={problem.message} problem={problem} />);
  if (!project) return null;
  return (
    <Callout tone="plain" title={`Project ${project.name}: ${unbroken(projectText(project))}`}>
      <span className="font-mono text-xs">{project.file}</span>{" "}
      <PageLink to="/settings/project" className="text-fg-1 underline underline-offset-2">
        What it does
      </PageLink>
    </Callout>
  );
}
