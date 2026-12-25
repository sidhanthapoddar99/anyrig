// What the providers said about an account and about what it holds, as words. They are the program's own.
import type { Checked, Held } from "./api";
import type { Tone } from "./server-state";

export const ACCOUNT_SAYS: Record<Checked["state"], { word: string; tone: Tone }> = {
  ready: { word: "ready", tone: "good" },
  "not-ready": { word: "not ready", tone: "bad" },
  "cannot-tell": { word: "cannot tell", tone: "warn" },
  "not-built": { word: "not built yet", tone: "plain" },
  "not-asked": { word: "not asked", tone: "plain" },
};

export const WHOSE_SAYS: Record<Held["whose"], { word: string; means: string; tone: Tone }> = {
  ours: { word: "this computer", means: "This computer started it. End a server under Servers, Running, and delete what is kept under Storage. A disk or an address that a server left goes only in the provider's own console.", tone: "good" },
  "other-anyrig": { word: "another anyrig", means: "Another computer with anyrig started it. End it there.", tone: "info" },
  "copied-tag": {
    word: "a copied tag",
    means: "It carries the tag of a server of this computer, and it is another one. anyrig never ends it.",
    tone: "warn",
  },
  "cannot-tell": {
    word: "cannot tell",
    means: "A record of this computer cannot be read, so nobody can tell. See Health, Problems.",
    tone: "warn",
  },
  "somebody-else": {
    word: "not anyrig",
    means: "Something else started it. End it where it was started.",
    tone: "plain",
  },
};

/** A need, as an example. */
export const NEED = "cpus=8,mem=32G";

/** Whether the search is a need. The service finds what fits one, and a page finds a part of a name itself. */
export const isNeed = (text: string) => text.includes("=");
