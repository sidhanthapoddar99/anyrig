import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { Quoted } from "@/components/quoted";
import { Refusal } from "@/components/refusal";
import { Input } from "@/components/ui/input";
import { Question } from "@/components/ui/question";
import { asServiceError, doKept, type KeptAct, newKey, quoteKept } from "@/lib/api";
import { useBegin } from "@/lib/hooks/use-begin";
import { useSettled } from "@/lib/hooks/use-settled";

export const DAYS = "How many days is it kept, from now?";

interface Props {
  title: string;
  yes: string;
  /** What it would do as the fields stand now. Null while one of them says nothing. */
  act: KeptAct | null;
  children?: ReactNode;
  onNo: () => void;
}

/** Asks before a bucket, a snapshot or an image is made, kept or deleted: what it costs, and what would be lost. */
export function KeptQuestion({ title, yes, act, children, onNo }: Props) {
  const [key] = useState(newKey);
  const [typed, setTyped] = useState("");
  const now = JSON.stringify(act);
  const asked = useSettled(now);
  const { data, error, isFetching } = useQuery({
    queryKey: ["quote", "kept", asked],
    queryFn: ({ signal }) => quoteKept(JSON.parse(asked) as KeptAct, signal),
    enabled: asked !== "null",
    // A quote is of one moment. What is deleted must be what a person read here, so it never changes by itself.
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 0,
  });
  const { begin, sending, refused, forget } = useBegin((what: { act: KeptAct; quote: NonNullable<typeof data> }) =>
    doKept(key, what.act, what.quote, typed),
  );
  const quote = asked === now && !isFetching && !error ? data : undefined;
  const word = quote?.word ?? null;
  const isMeant = word === null || typed.trim() === word.trim();
  const go = () => act && quote && begin({ act, quote });
  return (
    <Question
      title={title}
      yes={sending ? "Sending" : yes}
      ready={quote !== undefined && isMeant}
      sending={sending}
      onYes={go}
      onNo={onNo}
    >
      {children && <div onChange={forget}>{children}</div>}
      <Quoted facts={quote?.facts ?? null} places={[{ name: "What it does", like: "$00.00" }]} fresh={quote !== undefined} />
      {act?.act === "delete" && (
        <div>
          <label htmlFor="kept-word" className="block wrap-anywhere">
            {word === null ? "Looking it up" : `Nobody can bring it back. Type ${word} to delete it.`}
          </label>
          <Input
            id="kept-word"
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
      )}
      <Refusal why={refused ?? (error && asked === now ? asServiceError(error) : null)} />
    </Question>
  );
}

interface TextProps {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
}

/** One text of such a question. */
export const Text = ({ id, label, value, onChange }: TextProps) => (
  <div>
    <label htmlFor={id} className="block">
      {label}
    </label>
    <Input id={id} className="mt-1.5" value={value} autoComplete="off" onChange={(event) => onChange(event.target.value)} />
  </div>
);
