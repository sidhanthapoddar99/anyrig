import type { Problem } from "@/lib/api";
import { useSnapshot } from "./use-snapshot";

/**
 * What is wrong with config.toml. While there is something, the caps, the accounts and the own servers in the
 * numbers are only the defaults, so no page may say that there are none.
 */
export const useConfigProblems = (): Problem[] =>
  useSnapshot().problems.filter((problem) => problem.cause === "config");

/** What is wrong with the project file. Nothing starts from its folder until that is corrected. */
export const useProjectProblems = (): Problem[] =>
  useSnapshot().problems.filter((problem) => problem.cause === "project");
