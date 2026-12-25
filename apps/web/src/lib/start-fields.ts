// The form of a new server: its texts as they were typed, and the words for each field. The terminal UI has
// the same words, and a test holds these to the program's own.

export const FIELDS = {
  account: { title: "Account", help: "The account that pays. The word any lets anyrig choose among all." },
  server_type: {
    title: "Type",
    help: "The provider's own word for the machine, such as t3.small, or what it needs, such as cpus=8,mem=32G.",
  },
  region: { title: "Region", help: "Where it runs. Empty takes the account's region." },
  capacity: {
    title: "How it is paid",
    help: "Spot costs less, and the provider may take the server back at any time.",
  },
  count: { title: "How many", help: "How many servers of this kind, for one price and with one label. Empty starts one." },
  at_least: {
    title: "At least",
    help: "How many of them will do. With fewer, none is started and none is kept. Empty needs all.",
  },
  time: { title: "Time", help: "How long until it ends by itself, such as 2h, 90m or 1h30m." },
  traffic_out: {
    title: "Traffic out",
    help: "How much each server sends to the internet, such as 100G. All of its price is set aside from the start.",
  },
  name: { title: "Name", help: "A word to find it by. Empty makes one up from the type." },
  project: { title: "Project", help: "Its cost counts for this project." },
  labels: {
    title: "Labels",
    help: "To find it by, with a comma between two of them, such as run=7, team=red.",
  },
  description: { title: "What for", help: "A sentence for whoever sees it later." },
  max_usd: { title: "Most to pay", help: "Refuse the start when it could cost more dollars than this until its end." },
} as const;

/** Stands for all accounts where one is named. anyrig then chooses the best of them. No account can have this name. */
export const ANY = "any";

export type FieldName = keyof typeof FIELDS;
export type TextField = Exclude<FieldName, "capacity">;

export const CAPACITIES = { "on-demand": "on demand", spot: "spot" } as const;

/** What a form can ask for there. With `any`, anyrig takes the cheaper one of the two. */
export const HOWS = { ...CAPACITIES, any: "whichever is cheaper" } as const;
export type How = keyof typeof HOWS;

export type StartForm = Record<TextField, string> & { capacity: How };

export const EMPTY: StartForm = {
  account: "",
  server_type: "",
  region: "",
  capacity: "on-demand",
  count: "",
  at_least: "",
  time: "",
  traffic_out: "",
  name: "",
  project: "",
  labels: "",
  description: "",
  max_usd: "",
};

export const isField = (name: string | null): name is FieldName => name !== null && Object.hasOwn(FIELDS, name);
