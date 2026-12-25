import { type FormEvent, useEffect, useState } from "react";
import { InForce } from "./components/in-force";
import { PageLink } from "@/components/page-link";
import { Callout } from "@/components/callout";
import { Jobs } from "@/components/list/jobs";
import { Page } from "@/components/page";
import { Confirm } from "@/components/ui/dialog";
import { type StartQuote, start } from "@/lib/api";
import { calmPress } from "@/lib/hooks/use-calm-yes";
import { useBegin } from "@/lib/hooks/use-begin";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useJobs, useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { freshKey, nextForm, useDraft } from "@/lib/stores/start-form";
import { unbroken } from "@/lib/time";
import { Cost } from "./components/cost";
import { Fields } from "./components/fields";
import { usePrice } from "./functions/use-price";

/** The form of a new server, with its price beside it. */
export function Start({ page }: PageProps) {
  const { key, form } = useDraft();
  const price = usePrice(form);
  const [asked, setAsked] = useState<StartQuote | null>(null);
  const { begin, sending, refused, forget } = useBegin((quote: StartQuote) => start(key, form, quote), nextForm);
  const taken = refused?.cause === "key-taken";
  const known = useJobs().some((job) => job.key === key);

  // A start that arrived although its answer was lost. The form is for the next one then.
  useEffect(() => {
    if (known && !sending) nextForm();
    else if (taken) freshKey();
  }, [known, taken, sending]);
  // What was refused was about the form as it stood there.
  useEffect(forget, [form, forget]);

  const ask = (event: FormEvent) => {
    event.preventDefault();
    if (price.fresh && price.quote && !sending) setAsked(price.quote);
  };
  return (
    <Page title={page.title} question={page.question} width="overview">
      <NoAccount />
      <InForce />
      <form onSubmit={ask} onKeyDownCapture={calmPress} className="grid items-start gap-8 @3xl:grid-cols-[1fr_20rem]">
        <Fields form={form} wrong={refused ?? price.wrong} />
        <Cost form={form} price={price} refused={refused} sending={sending} />
      </form>
      <Jobs />
      <Confirm
        open={asked !== null}
        title="Start this server?"
        yes="Start it"
        onYes={() => {
          if (asked) begin(asked);
          setAsked(null);
        }}
        onNo={() => setAsked(null)}
      >
        {asked && <Everything quote={asked} />}
      </Confirm>
    </Page>
  );
}

const Everything = ({ quote }: { quote: StartQuote }) => (
  <>
    {quote.all.map(({ name, value }, at) => (
      <span key={at} className="grid grid-cols-[8rem_1fr] gap-x-3 py-0.5">
        <span>{name}</span>
        <span className="text-fg-1 wrap-anywhere">{unbroken(value)}</span>
      </span>
    ))}
    {quote.same_name && <span className="mt-2 block text-warn">{quote.same_name}</span>}
    <span className="mt-2 block text-fg-1">It costs money from now until it ends.</span>
  </>
);

function NoAccount() {
  const { accounts } = useSnapshot();
  const unknown = useConfigProblems().length > 0;
  if (accounts.length > 0) return null;
  return (
    <Callout tone="info" title={unknown ? "The accounts are not known here" : "You have no account yet"}>
      {unknown ? "config.toml cannot be read, so nothing can be started. " : "A start needs one to pay for it. "}
      <PageLink to={unknown ? "/health/problems" : "/accounts/cloud"} className="text-fg-1 underline underline-offset-2">
        {unknown ? "See what to do" : "Show me how"}
      </PageLink>
    </Callout>
  );
}
