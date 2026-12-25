// What the project file in force allows, in the program's own words.
import type { Project } from "./api";
import { price } from "./money";
import { count } from "./utils";

/** Such as `only aws, only us-east-1, at most $5.00 in 24 hours, an end within 4 hours`. */
export function projectText({ providers, region, day, hours }: Project): string {
  const words = [providers.length === 0 ? "no provider" : `only ${providers.join(" and ")}`];
  if (region !== null) words.push(`only ${region}`);
  if (day !== null) words.push(`at most ${price(day)} in 24 hours`);
  if (hours !== null) words.push(`an end within ${count(hours, "hour")}`);
  return words.join(", ");
}

/** `run=7, team=red`, or nothing. */
export const labelsText = ({ labels }: Project): string | null =>
  Object.entries(labels)
    .map(([name, value]) => `${name}=${value}`)
    .join(", ") || null;
