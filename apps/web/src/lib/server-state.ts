// What the state of a server means for a person. Never told by colour alone: each has a word and, when it
// needs one, a sentence.
import type { Server } from "./api";
import { ago, when } from "./time";

export type Tone = "good" | "warn" | "bad" | "info" | "plain";

export interface ServerSays {
  label: string;
  tone: Tone;
  /** What it means and what to do. Nothing for a server that simply runs or is gone. */
  means: string | null;
}

/** The time it ends by itself: proved, or else the latest one that money is reserved for. */
export const endOf = (server: Server) => server.proved_end ?? server.reserved_end;

export function serverSays(server: Server, now: number): ServerSays {
  const end = endOf(server);
  switch (server.state) {
    case "gone":
      return { label: "Gone", tone: "plain", means: null };
    case "ending":
      return {
        label: "Ending",
        tone: "warn",
        means: "It is being ended. It may still bill until the provider says that it is gone.",
      };
    case "wanted":
      return {
        label: "Asked for",
        tone: "info",
        means: "anyrig asked the provider for it, and does not know yet whether it exists. It may already bill.",
      };
    case "pending":
    case "proved":
      if (Date.parse(end) <= now) {
        return {
          label: "Past its end",
          tone: "bad",
          means: `It had to end ${when(end, now)}, ${ago(end, now)}. The provider has not said that it is gone, so it may still bill. Look for it in the provider's own console.`,
        };
      }
      return server.state === "proved"
        ? { label: "Running", tone: "good", means: null }
        : {
            label: "End not proved",
            tone: "warn",
            means: "It has not proved yet that it can end by itself. If it cannot, anyrig ends it.",
          };
  }
}

/** Whether a person should look at it. */
export const needsLook = (says: ServerSays) => says.tone === "bad" || says.tone === "warn";
