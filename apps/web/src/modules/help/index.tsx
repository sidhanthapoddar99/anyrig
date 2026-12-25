import type { ReactNode } from "react";
import { Badge } from "@/components/badge";
import { CopyText } from "@/components/copy-text";
import { Page, Part } from "@/components/page";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import type { Tone } from "@/lib/server-state";

const HOW = [
  "Every server gets an end when it starts. It ends itself then, also when this computer is off.",
  "A cap is the most you spend in 24 hours or in a month. A start that could pass it is refused.",
  "The cost here is anyrig's own count from the price per hour. It is never too low, and the provider's bill can differ.",
  "Your logins stay in the provider's own tools. anyrig only knows their names.",
];

const STATES: [string, Tone, string][] = [
  ["Asked for", "info", "The provider was asked for it, and it is not known yet whether it exists."],
  ["End not proved", "warn", "It exists, and has not proved yet that it can end by itself."],
  ["Running", "good", "It is in use, and it ends by itself."],
  ["Not running", "bad", "Its provider does not show that it runs, and it can end itself only while it does. Its disk may cost money."],
  ["Ending", "warn", "It is being ended. It may still cost money until the provider says that it is gone."],
  ["Past its end", "bad", "It had to be gone by now, and the provider has not said so."],
  ["Gone", "plain", "The provider says that it is gone."],
];

const COMMANDS: [string, string][] = [
  ["anyrig", "Opens the same pages in the terminal"],
  ["anyrig web", "Opens this page, signed in"],
  ["anyrig service", "Says whether the background service runs, and what it does"],
  ["anyrig status", "Says whether each account can start a server, and what is missing"],
  ["anyrig types", "Lists the machines you can rent, cheapest first"],
  ["anyrig quotas", "Shows how much each provider lets you rent at once"],
  ["anyrig reserved", "Lists what you have paid for already"],
  ["anyrig up", "Shows the price, asks, and starts a server that ends by itself"],
  ["anyrig ps", "Lists the open servers"],
  ["anyrig ps --all", "Shows what costs money on the accounts, whoever started it"],
  ["anyrig extend", "Lets a server run longer"],
  ["anyrig down", "Ends a server now"],
  ["anyrig history", "Lists what ran before"],
  ["anyrig config show", "Lists every setting and where it comes from"],
  ["anyrig cost", "Shows what was spent, what the providers bill, and what costs money without a server"],
  ["anyrig cli", "Runs the provider's own command line with your account and region"],
  ["anyrig update", "Brings anyrig to the newest release"],
];

const KEYS: [string, string][] = [
  ["Ctrl K or /", "Find a page or a server"],
  ["Tab", "Go to the next control"],
  ["Esc", "Close a menu or a dialog"],
  ["← and →", "Go from day to day in the cost chart"],
];

const Rows = ({ rows }: { rows: [key: string, name: ReactNode, what: string][] }) => (
  <dl className="divide-y divide-border-1 rounded-card border border-border-1">
    {rows.map(([key, name, what]) => (
      <div key={key} className="grid items-center gap-x-6 gap-y-1 px-4 py-2.5 sm:grid-cols-[14rem_1fr]">
        <dt>{name}</dt>
        <dd className="text-fg-2">{what}</dd>
      </div>
    ))}
  </dl>
);

/** How anyrig works, in short. */
export function Help({ page }: PageProps) {
  const { settings } = useSnapshot();
  return (
    <Page title={page.title} question={page.question} width="overview">
      <Part title="How it keeps the cost in hand">
        <ul className="list-disc space-y-1 pl-5 marker:text-fg-3">
          {HOW.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      </Part>
      <Part title="What the state of a server means">
        <Rows rows={STATES.map(([label, tone, what]) => [label, <Badge key={label} tone={tone}>{label}</Badge>, what])} />
      </Part>
      <Part title="Commands">
        <Rows rows={COMMANDS.map(([line, what]) => [line, <CopyText key={line} text={line} what={line} />, what])} />
      </Part>
      <Part title="Keys">
        <Rows rows={KEYS.map(([key, what]) => [key, <kbd key={key} className="font-sans">{key}</kbd>, what])} />
      </Part>
      <Part title="The settings file">
        <p className="text-fg-2">Accounts and your own servers are written there by hand. The simple settings can be changed here too.</p>
        <CopyText text={settings.file} what="the path" />
      </Part>
    </Page>
  );
}
