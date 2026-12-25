import { Input } from "@/components/ui/input";
import { Select } from "@/components/ui/select";
import type { ServiceError } from "@/lib/api";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { ANY, CAPACITIES, type Capacity, type FieldName, type StartForm, type TextField } from "@/lib/start-fields";
import { changeForm } from "@/lib/stores/start-form";
import { leftOut } from "../functions/left-out";
import { Field, idsOf } from "./field";
import { Types } from "./types";

/** Stands for the default account in the list, where an empty text is not allowed. No account can have this name. */
const DEFAULT = "\u0000default";

/** What a phone offers to type with. */
const KEYBOARDS: Partial<Record<FieldName, "decimal" | "numeric">> = { max_usd: "decimal", count: "numeric", at_least: "numeric" };

interface Props {
  form: StartForm;
  /** What the service refuses, at the field that is the reason. */
  wrong: ServiceError | null;
}

/** The form: what a start needs first, then what only helps to find the server again. */
export function Fields({ form, wrong }: Props) {
  const at = (name: FieldName) => (wrong?.field === name ? wrong : null);
  const typed = (name: Exclude<TextField, "account">) => (
    <Field name={name} wrong={at(name)}>
      <div className="flex gap-2">
        <Text name={name} form={form} invalid={at(name) !== null} />
        {name === "server_type" && <Types form={form} />}
      </div>
    </Field>
  );
  return (
    <div className="@container flex min-w-0 flex-col gap-5">
      <Field name="account" wrong={at("account")}>
        <Account form={form} />
      </Field>
      {typed("server_type")}
      {typed("region")}
      <Field name="capacity" wrong={at("capacity")}>
        <Select
          value={form.capacity}
          options={Object.entries(CAPACITIES).map(([value, label]) => ({ value, label }))}
          onChange={(capacity) => changeForm({ capacity: capacity as Capacity })}
          labelledBy={idsOf("capacity").title}
          describedBy={idsOf("capacity").says}
          className="w-full"
        />
      </Field>
      {typed("count")}
      {typed("at_least")}
      {typed("time")}
      {typed("traffic_out")}
      {typed("name")}
      {typed("project")}
      {typed("labels")}
      {typed("description")}
      {typed("max_usd")}
    </div>
  );
}

function Account({ form }: { form: StartForm }) {
  const { accounts } = useSnapshot();
  const usual = accounts.find((account) => account.default);
  const others = accounts.flatMap((account) => (account.default ? [] : [account.name]));
  // One that was taken out of config.toml since it was chosen.
  if (form.account && form.account !== ANY && !others.includes(form.account)) others.push(form.account);
  const none = accounts.length === 0 ? "you have none yet" : "you choose";
  return (
    <Select
      value={form.account || DEFAULT}
      options={[
        ...(accounts.length > 0 ? [{ value: ANY, label: "Let anyrig choose" }] : []),
        { value: DEFAULT, label: usual ? `${usual.name}, your default` : none },
        ...others.map((name) => ({ value: name, label: name })),
      ]}
      onChange={(name) => changeForm({ account: name === DEFAULT ? "" : name })}
      labelledBy={idsOf("account").title}
      describedBy={idsOf("account").says}
      className="w-full"
    />
  );
}

function Text({ name, form, invalid }: { name: Exclude<TextField, "account">; form: StartForm; invalid: boolean }) {
  const ids = idsOf(name);
  return (
    <Input
      id={ids.id}
      value={form[name]}
      placeholder={leftOut(name, form, useSnapshot())}
      autoComplete="off"
      autoCapitalize="off"
      spellCheck={name === "description"}
      inputMode={KEYBOARDS[name]}
      aria-describedby={ids.says}
      aria-invalid={invalid || undefined}
      onChange={(event) => changeForm({ [name]: event.target.value })}
    />
  );
}
