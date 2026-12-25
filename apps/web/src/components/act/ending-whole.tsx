import { type ReactNode, useState } from "react";
import { Refusal } from "@/components/refusal";
import { Input } from "@/components/ui/input";
import { Question } from "@/components/ui/question";
import { useFleetsChange } from "@/lib/hooks/use-fleets";

interface Props {
  title: string;
  yes: string;
  /** What has to be typed, whole. */
  name: string;
  /** What ends, and what is lost with it. */
  children: ReactNode;
  end: (typed: string) => Promise<unknown>;
  onClose: () => void;
}

/** Ends something with several servers, after its whole name was typed. The service checks the name again. */
export function EndingWhole({ title, yes, name, children, end, onClose }: Props) {
  const [typed, setTyped] = useState("");
  const { go, sending, refused, forget } = useFleetsChange(end, onClose);
  const send = () => go(typed);
  return (
    <Question
      title={title}
      yes={sending ? "Ending" : yes}
      ready={typed.trim() === name}
      sending={sending}
      onYes={send}
      onEnter={send}
      onNo={onClose}
    >
      <div>
        {children}
        <label htmlFor="ending" className="mt-1 block wrap-anywhere">
          Type its name to go on: {name}
        </label>
        <Input
          id="ending"
          className="mt-1.5"
          value={typed}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          onChange={(event) => {
            setTyped(event.target.value);
            forget();
          }}
        />
      </div>
      <Refusal why={refused} />
    </Question>
  );
}
