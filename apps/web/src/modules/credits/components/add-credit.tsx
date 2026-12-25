import { useMutation } from "@tanstack/react-query";
import { type FormEvent, useId, useState } from "react";
import { Part } from "@/components/page";
import { Refusal } from "@/components/refusal";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select } from "@/components/ui/select";
import { addCredit, asServiceError, type NewCredit } from "@/lib/api";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { say } from "@/lib/stores/notice";

const EMPTY = { name: "", amount: "", unit: "usd", expires: "" };
const FIELDS: { name: Exclude<keyof NewCredit, "account">; title: string; example: string; type?: string }[] = [
  { name: "name", title: "Name", example: "Startup credit" },
  { name: "amount", title: "Left now", example: "300" },
  { name: "unit", title: "Unit", example: "usd or compute units" },
  { name: "expires", title: "Last day, if you know it", example: "2027-03-31", type: "date" },
];

/** A credit that its provider does not tell. The service reads the texts and says what is wrong with them. */
export function AddCredit({ onChanged }: { onChanged: () => void }) {
  const { accounts } = useSnapshot();
  const id = useId();
  const [account, setAccount] = useState("");
  const [typed, setTyped] = useState(EMPTY);
  const add = useMutation({
    mutationFn: addCredit,
    onSuccess: ({ says }) => {
      say(says);
      setTyped(EMPTY);
      onChanged();
    },
  });
  const first = accounts.find((one) => one.default) ?? accounts[0];
  if (!first) return null;
  const chosen = account || first.name;
  const send = (event: FormEvent) => {
    event.preventDefault();
    if (!add.isPending) add.mutate({ ...typed, account: chosen });
  };
  return (
    <Part title="Type one in">
      <form onSubmit={send} className="flex flex-col gap-3">
        <div className="grid gap-3 @lg:grid-cols-2">
          <div>
            <span id={`${id}-account`}>Account</span>
            <Select
              labelledBy={`${id}-account`}
              className="w-full"
              value={chosen}
              options={accounts.map(({ name }) => ({ value: name, label: name }))}
              onChange={setAccount}
            />
          </div>
          {FIELDS.map(({ name, title, example, type }) => (
            <label key={name}>
              {title}
              <Input
                type={type}
                value={typed[name]}
                placeholder={example}
                onChange={(event) => setTyped({ ...typed, [name]: event.target.value })}
              />
            </label>
          ))}
        </div>
        <Refusal why={add.error ? asServiceError(add.error) : null} />
        <div>
          <Button type="submit" look="main" disabled={add.isPending}>
            Keep it
          </Button>
        </div>
      </form>
    </Part>
  );
}
