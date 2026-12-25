import { isNeed } from "@/lib/looks";
import { useSettled } from "./use-settled";

/** What was typed into a search of the types: a need for the service, or a part of a name for the page. */
export function useNeed(typed: string): { need: string; find: string; settled: boolean } {
  const text = typed.trim();
  const asked = useSettled(text);
  if (!isNeed(text)) return { need: "", find: text, settled: true };
  return { need: isNeed(asked) ? asked : "", find: "", settled: asked === text };
}
