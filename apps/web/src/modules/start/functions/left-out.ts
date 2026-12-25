// What counts when a field of the form is left empty. It stands there in grey, so nobody has to guess.
import type { Snapshot } from "@/lib/api";
import { valueText } from "@/lib/setting-text";
import { labelsText } from "@/lib/project";
import { ANY, type StartForm, type TextField } from "@/lib/start-fields";

type Known = Pick<Snapshot, "accounts" | "settings" | "project">;

/** The account that pays: the one that was chosen, or the default one. */
export const accountOf = ({ accounts }: Pick<Known, "accounts">, name: string) =>
  accounts.find((account) => (name ? account.name === name : account.default));

export function leftOut(field: Exclude<TextField, "account">, form: StartForm, known: Known): string {
  switch (field) {
    case "server_type":
      return form.account === ANY ? "what it needs, or a type" : "you choose";
    case "region": {
      if (known.project?.region) return `${known.project.region}, the only one in ${known.project.name}`;
      if (form.account === ANY) return "each account's own region";
      const region = accountOf(known, form.account)?.region;
      return region ? `${region}, the account's region` : "the account's region";
    }
    case "time": {
      const hours = known.settings.fields.find((setting) => setting.key === "defaults.hours");
      return hours ? `${valueText(hours.value, false)} hours, your default` : "your default";
    }
    case "count":
      return "one";
    case "at_least":
      return "all of them";
    case "name":
      return "made up from the type";
    case "project":
      return known.project ? `${known.project.name}, from the project file` : "none";
    case "labels": {
      const labels = known.project && labelsText(known.project);
      return labels ? `${labels}, from the project file` : "none";
    }
    case "max_usd":
      return "only your caps";
    default:
      return "none";
  }
}
