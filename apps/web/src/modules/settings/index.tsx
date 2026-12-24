import { ConfigProblem } from "@/components/config-problem";
import { Page } from "@/components/page";
import { SettingsGroup, SettingsGroups } from "@/components/settings";
import { useConfigProblems } from "@/lib/hooks/use-config-problems";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";
import { Setting } from "./components/setting";
import { ThemeChoice } from "./components/theme-choice";

/** The settings of one page. While the file cannot be read, their values are not known and the service refuses every change. */
function Groups({ page }: PageProps) {
  const unknown = useConfigProblems().length > 0;
  const fields = useSnapshot().settings.fields.filter((field) => field.page === page.id);
  if (unknown) return null;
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
  return (
    <Page title={page.title} question={page.question} width="settings">
      <SettingsGroups>
        <ConfigProblem />
        <SettingsGroup title="This page">
          <ThemeChoice />
        </SettingsGroup>
        <Groups page={page} />
      </SettingsGroups>
    </Page>
  );
}

/** What a new server gets, and what may be spent. */
export function CapSettings({ page }: PageProps) {
  return (
    <Page title={page.title} question={page.question} width="settings">
      <SettingsGroups>
        <ConfigProblem />
        <Groups page={page} />
      </SettingsGroups>
    </Page>
  );
}
