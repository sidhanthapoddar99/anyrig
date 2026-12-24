// How a copy to or from a server went, as a word.
import type { Copy } from "./api";
import type { Tone } from "./server-state";

export interface CopySays {
  /** The same word for the same outcome, for the filter. */
  is: "Going on" | "Whole" | "Broke off" | "Not known";
  tone: Tone;
}

/** `serverOpen` says whether its server may still be there. A copy cannot outlive its server. */
export function copySays({ ended_at, outcome }: Copy, serverOpen: boolean): CopySays {
  if (outcome === "whole") return { is: "Whole", tone: "good" };
  if (outcome === "broken-off") return { is: "Broke off", tone: "bad" };
  if (outcome === null && !ended_at && serverOpen) return { is: "Going on", tone: "info" };
  return { is: "Not known", tone: "plain" };
}
