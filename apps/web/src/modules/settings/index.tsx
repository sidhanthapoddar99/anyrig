import { ConfigProblem } from "@/components/config-problem";
import { Page } from "@/components/page";
import { SettingsGroup, SettingsGroups } from "@/components/settings";
import type { Field } from "@/lib/api";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { Setting } from "./components/setting";
import { ThemeChoice } from "./components/theme-choice";

/** The groups on the page about servers and money. Every other one, also a new one, stands on the first page. */
const MONEY = ["New servers", "Caps"];

/** While the file cannot be read, its values are not known and the service refuses every change. */
function Groups({ fields }: { fields: Field[] }) {
  if (useConfigProblems().length > 0) return null;
  return [...new Set(fields.map((field) => field.group))].map((group) => (
    <SettingsGroup key={group} title={group}>
      {fields
        .filter((field) => field.group === group)
        .map((field) => (
          <Setting key={field.key} field={field} />
        ))}
    </SettingsGroup>
  ));
}

/** How anyrig looks and behaves. */
export function GeneralSettings({ page }: PageProps) {
  const { fields } = useSnapshot().settings;
  return (
    <Page title={page.title} question={page.question} width="settings">
      <SettingsGroups>
        <ConfigProblem />
        <SettingsGroup title="This page">
          <ThemeChoice />
        </SettingsGroup>
        <Groups fields={fields.filter((field) => !MONEY.includes(field.group))} />
      </SettingsGroups>
    </Page>
  );
}

/** What a new server gets, and what may be spent. */
export function CapSettings({ page }: PageProps) {
  const { fields } = useSnapshot().settings;
  return (
    <Page title={page.title} question={page.question} width="settings">
      <SettingsGroups>
        <ConfigProblem />
        <Groups fields={fields.filter((field) => MONEY.includes(field.group))} />
      </SettingsGroups>
    </Page>
  );
}
