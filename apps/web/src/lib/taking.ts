// What a person reads about a provider that takes a server back.
import type { EndedHow, Server } from "./api";

export const ENDED: Record<EndedHow, string> = {
  "by-itself": "By itself",
  "by-you": "By you",
  "taken-back": "Taken back by its provider",
  "went-early": "Before its end, by nobody here",
  "not-known": "not known",
};

/** How it came to its end. Null for one that is open, and for a record that does not say it. */
export const endedHow = ({ taking }: Server) => (taking?.ended_how ? ENDED[taking.ended_how] : null);

/** Whether a warning comes before. Null for a server that nobody can take back, and once the warning is there. */
export function warningOf({ capacity, open, taking }: Server): string | null {
  if (!open || capacity !== "spot" || taking?.notice) return null;
  if (taking?.gives_notice === false) return "None, its provider may take this one back without a word";
  if (taking?.gives_notice) return "Its provider announces it shortly before";
  return "Not known, because nothing on it watches for one yet";
}
