// How one of the person's own servers is, as a word. The words are the program's own.
import type { OwnServer } from "./api";
import type { Tone } from "./server-state";

export const OWN_SAYS: Record<OwnServer["state"], { word: string; tone: Tone }> = {
  reachable: { word: "reachable", tone: "good" },
  "not-reachable": { word: "off or not reachable", tone: "warn" },
  "another-host-key": { word: "another host key", tone: "bad" },
  "login-refused": { word: "login refused", tone: "bad" },
  "not-asked": { word: "not asked yet", tone: "plain" },
  "not-confirmed": { word: "not confirmed yet", tone: "plain" },
  "not-in-the-file": { word: "not in the config", tone: "plain" },
};

/** A load of 125 hundredths as `1.25`, the way the server itself writes it. */
export const load = (percent: number) => (percent / 100).toFixed(2);
