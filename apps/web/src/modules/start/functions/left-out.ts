// What counts when a field of the form is left empty. It stands there in grey, so nobody has to guess.
import type { Snapshot } from "@/lib/api";
import { valueText } from "@/lib/setting-text";
import type { StartForm, TextField } from "@/lib/start-fields";

type Known = Pick<Snapshot, "accounts" | "settings">;

/** The account that pays: the one that was chosen, or the default one. */
export const accountOf = ({ accounts }: Pick<Known, "accounts">, name: string) =>
  accounts.find((account) => (name ? account.name === name : account.default));

export function leftOut(field: Exclude<TextField, "account">, form: StartForm, known: Known): string {
  switch (field) {
    case "server_type":
      return "you choose";
    case "region": {
      const region = accountOf(known, form.account)?.region;
      return region ? `${region}, the account's region` : "the account's region";
    }
    case "time": {
      const hours = known.settings.fields.find((setting) => setting.key === "defaults.hours");
      return hours ? `${valueText(hours.value, false)} hours, your default` : "your default";
    }
    case "name":
      return "made up from the type";
    case "max_usd":
      return "only your caps";
    default:
      return "none";
  }
}
