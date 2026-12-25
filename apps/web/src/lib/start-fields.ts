// The form of a new server: its texts as they were typed, and the words for each field. The terminal UI has
// the same words, and a test holds these to the program's own.

export const FIELDS = {
  account: { title: "Account", help: "The account that pays." },
  server_type: { title: "Type", help: "The provider's own word for the machine, such as t3.small." },
  region: { title: "Region", help: "Where it runs. Empty takes the account's region." },
  capacity: {
    title: "How it is paid",
    help: "Spot costs less, and the provider may take the server back at any time.",
  },
  time: { title: "Time", help: "How long until it ends by itself, such as 2h, 90m or 1h30m." },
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
export type Capacity = keyof typeof CAPACITIES;

export type StartForm = Record<TextField, string> & { capacity: Capacity };

export const EMPTY: StartForm = {
  account: "",
  server_type: "",
  region: "",
  capacity: "on-demand",
  time: "",
  name: "",
  project: "",
  labels: "",
  description: "",
  max_usd: "",
};

export const isField = (name: string | null): name is FieldName => name !== null && Object.hasOwn(FIELDS, name);
