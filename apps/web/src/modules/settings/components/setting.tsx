import { useState } from "react";
import { SettingRow } from "@/components/settings";
import { Button } from "@/components/ui/button";
import { Confirm } from "@/components/ui/dialog";
import type { Field } from "@/lib/api";
import { useChangeSetting } from "@/lib/hooks/use-change-setting";
import { valueText } from "@/lib/setting-text";
import { loosens } from "../functions/entry";
import { Control } from "./control";

interface Asked {
  send: unknown;
  amount: unknown;
}

/** One setting with its control, where its value comes from, and what was said against the last change. */
export function Setting({ field }: { field: Field }) {
  const { change, saving, refused, forget } = useChangeSetting(field.key);
  const [asked, setAsked] = useState<Asked | null>(null);
  // Raised by one to throw away what stands in the box.
  const [round, setRound] = useState(0);
  const [wrong, setWrong] = useState<string | null>(null);
  const id = `setting-${field.key.replace(".", "-")}`;
  const isMoney = field.is === "dollars";
  const fresh = () => setRound((old) => old + 1);
  const silence = () => {
    setWrong(null);
    forget();
  };

  const send = (value: unknown) => change(value, { onSuccess: fresh });
  const want = (value: unknown, amount: unknown = value) => {
    silence();
    if (loosens(field, amount)) setAsked({ send: value, amount });
    else send(value);
  };
  const error = wrong ?? refused?.message;

  return (
    <SettingRow
      id={id}
      title={field.title}
      what={field.what}
      control={
        <Control
          round={round}
          id={id}
          field={field}
          saving={saving}
          invalid={Boolean(error)}
          onWant={want}
          onWrong={setWrong}
          onReset={() => {
            silence();
            fresh();
          }}
        />
      }
    >
      <div className="flex min-h-7 flex-wrap items-center gap-x-3 text-xs text-fg-2">
        {field.line === null ? (
          "This is the default"
        ) : (
          <>
            From config.toml, line {field.line}
            <Button
              look="bare"
              className="h-6 px-1.5 text-xs underline underline-offset-2"
              disabled={saving}
              aria-label={`Use the default for ${field.title}`}
              onClick={() => want(null, field.default)}
            >
              Use the default: {isMoney && field.default === null ? "no limit" : valueText(field.default, isMoney)}
            </Button>
          </>
        )}
      </div>
      <div id={`${id}-error`} role="alert" className="text-bad wrap-anywhere">
        {error && <p>{error}</p>}
        {!wrong && refused && <p className="text-fg-2">{refused.fix}</p>}
      </div>
      <Confirm
        open={asked !== null}
        title={asked?.amount === null ? `Remove this cap?` : `Raise this cap?`}
        yes={asked?.amount === null ? "Remove the cap" : "Raise the cap"}
        onYes={() => asked && send(asked.send)}
        onNo={() => {
          setAsked(null);
          fresh();
        }}
      >
        {field.title}: now {valueText(field.value, isMoney)}, then{" "}
        {asked?.amount === null ? "no limit" : valueText(asked?.amount, isMoney)}.{" "}
        {isMoney ? "anyrig may then spend more than it may now." : "A server may then run longer, and cost more."}
      </Confirm>
    </SettingRow>
  );
}
