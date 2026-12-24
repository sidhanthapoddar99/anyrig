import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { Problem } from "./callout";

/** Says when config.toml cannot be read, and what is not known because of it. */
export function ConfigProblem() {
  const wrong = useConfigProblems();
  if (wrong.length === 0) return null;
  return (
    <div className="mb-6 flex flex-col gap-3">
      {wrong.map((problem) => (
        <Problem key={problem.message} problem={problem} />
      ))}
      <p className="text-fg-2">
        Until this is fixed, anyrig cannot read the file. The caps, the accounts and your own servers in it are not known here.
      </p>
    </div>
  );
}
