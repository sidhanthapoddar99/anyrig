// What the state of a server means for a person. Never told by colour alone: each has a word and, when it
// needs one, a sentence.
import type { Server } from "./api";
import { ago, when } from "./time";

export type Tone = "good" | "warn" | "bad" | "info" | "plain";

export interface ServerSays {
  label: string;
  tone: Tone;
  /** What it means. Nothing for a server that simply runs or is gone. */
  means: string | null;
}

export interface End {
  at: string;
  /** False when `at` is only the planned end. The server may then never end by itself, so no page may promise it. */
  proved: boolean;
}

export const endOf = ({ proved_end, reserved_end }: Server): End =>
  proved_end === null ? { at: reserved_end, proved: false } : { at: proved_end, proved: true };

export function serverSays(server: Server, now: number): ServerSays {
  const end = endOf(server);
  switch (server.state) {
    case "gone":
      if (!server.is_end_unknown) return { label: "Gone", tone: "plain", means: null };
      if (server.gone_at !== null && Date.parse(server.gone_at) < Date.parse(end.at)) {
        return {
          label: "Gone before its end",
          tone: "warn",
          means:
            "Nobody here ended it, so what it did may not be finished. Nobody saw when it went, so its cost is the most that it can be.",
        };
      }
      return {
        label: "Ended, time not known",
        tone: "plain",
        means: "Nobody saw it end at its time, so its cost is the most that it can be.",
      };
    case "ending":
      return {
        label: "Ending",
        tone: "warn",
        means: "It is being ended. It may still cost money until the provider says that it is gone.",
      };
    case "wanted":
      return {
        label: "Asked for",
        tone: "info",
        means: "anyrig asked the provider for it, and does not know yet whether it exists. It may already bill.",
      };
    case "pending":
    case "proved":
      if (Date.parse(end.at) <= now) {
        const time = `${when(end.at, now)}, ${ago(end.at, now)}`;
        const had = end.proved ? `It had to end ${time}.` : `Its planned end was ${time}, and it never proved that it can end by itself.`;
        return {
          label: "Past its end",
          tone: "bad",
          means: `${had} The provider has not said that it is gone, so it may still cost money.`,
        };
      }
      if (server.state === "pending") {
        return {
          label: "End not proved",
          tone: "warn",
          means: "It has not proved yet that it can end by itself. If it cannot, anyrig ends it.",
        };
      }
      return server.not_running_since
        ? {
            label: "Not running",
            tone: "bad",
            means: "Its provider does not show that it runs, and it can end itself only while it does. Its disk may cost money.",
          }
        : { label: "Running", tone: "good", means: null };
  }
}
