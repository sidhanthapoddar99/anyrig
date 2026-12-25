import { type KeyboardEvent, useState } from "react";
import { Input } from "@/components/ui/input";
import { Select } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import type { Field } from "@/lib/api";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { readEntry, textOf } from "../functions/entry";

export interface ControlProps {
  id: string;
  field: Field;
  saving: boolean;
  invalid: boolean;
  /** A new number throws away what stands in the box. The box itself stays, and so does the focus in it. */
  round: number;
  /** Asks for a new value. `amount` is the same one in the unit of `field.value`, when that differs. */
  onWant: (send: unknown, amount?: unknown) => void;
  onWrong: (why: string) => void;
  /** Throws away what was typed, and what was said against it. */
  onReset: () => void;
}

/** Stands for "no account" in the list, where an empty text is not allowed. No account can have this name. */
const NOBODY = "\u0000none";

/** The control for each kind of setting. A switch and a choice save at once. */
export function Control(props: ControlProps) {
  const { id, field, saving, onWant } = props;
  const { accounts } = useSnapshot();
  const texts = { labelledBy: `${id}-title`, describedBy: `${id}-what ${id}-error` };
  switch (field.is) {
    case "switch":
      return (
        <Switch
          checked={field.value === true}
          disabled={saving}
          onCheckedChange={(on) => onWant(on)}
          aria-labelledby={texts.labelledBy}
          aria-describedby={texts.describedBy}
        />
      );
    case "choice":
      return (
        <Select
          value={String(field.value)}
          options={field.of.map((word) => ({ value: word, label: word }))}
          onChange={(word) => word !== field.value && onWant(word)}
          disabled={saving}
          {...texts}
        />
      );
    case "account":
      return (
        <Select
          value={typeof field.value === "string" ? field.value : NOBODY}
          options={[{ value: NOBODY, label: "None" }, ...accounts.map(({ name }) => ({ value: name, label: name }))]}
          onChange={(name) => name !== (field.value ?? NOBODY) && onWant(name === NOBODY ? null : name)}
          disabled={saving}
          {...texts}
        />
      );
    case "hours":
    case "minutes":
    case "dollars":
      return <Box {...props} />;
  }
}

/** A text that is saved on Enter or when the person leaves it. Escape puts the old one back. */
function Box({ id, field, saving, invalid, round, onWant, onWrong, onReset }: ControlProps) {
  const [draft, setDraft] = useState<string | null>(null);
  // What was sent last. Leaving the box after a refusal must not send the same thing again.
  const [sent, setSent] = useState<string | null>(null);
  const [seen, setSeen] = useState(round);
  if (seen !== round) {
    setSeen(round);
    setDraft(null);
    setSent(null);
  }
  const now = textOf(field);

  const save = () => {
    if (draft === null || draft === sent) return;
    const entry = readEntry(field, draft);
    if (!entry.ok) return onWrong(entry.why);
    if (entry.amount === (field.value ?? null)) return setDraft(null);
    setSent(draft);
    onWant(entry.send, entry.amount);
  };
  const press = (event: KeyboardEvent) => {
    if (event.key === "Enter") {
      // Or the same press would answer the question that saving may open.
      event.preventDefault();
      save();
    }
    if (event.key === "Escape") onReset();
  };

  return (
    <div className="relative w-40">
      {field.is === "dollars" && (
        <span className="absolute top-1 left-2.5 text-fg-2" aria-hidden>
          $
        </span>
      )}
      <Input
        value={draft ?? now}
        placeholder={field.is === "dollars" ? "no limit" : undefined}
        inputMode={field.is === "dollars" ? "decimal" : "numeric"}
        autoComplete="off"
        readOnly={saving}
        aria-labelledby={`${id}-title`}
        aria-describedby={`${id}-what ${id}-error`}
        aria-invalid={invalid || undefined}
        className={field.is === "dollars" ? "pl-6" : undefined}
        onChange={(event) => {
          setDraft(event.target.value);
          setSent(null);
        }}
        onBlur={save}
        onKeyDown={press}
      />
    </div>
  );
}
