import type { Refusal as Why } from "@/lib/api";
import type { ServiceError } from "@/lib/api";
import { Callout } from "./callout";
import { Refusal } from "./refusal";

/** Why the list is not there, and what in it cannot be read. */
export const UnreadKept = ({ wrong, problems = [] }: { wrong: ServiceError | null; problems?: Why[] }) => (
  <>
    {wrong && <Refusal why={wrong} />}
    {problems.map(({ message, fix }) => (
      <Callout key={message} tone="bad" title={message}>
        {fix}
      </Callout>
    ))}
  </>
);
