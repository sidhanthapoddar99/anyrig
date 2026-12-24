import { Lock } from "lucide-react";
import { Tag } from "@/components/badge";
import { Page, Part as Box } from "@/components/page";
import { SettingsGroup, SettingsGroups } from "@/components/settings";
import type { Page as MenuPage, Part, Plan } from "@/lib/api";
import { phaseName } from "@/lib/phases";
import { LockedSetting } from "./components/locked-setting";
import { LockedSwitches } from "./components/locked-switches";
import { PlannedTable } from "./components/planned-table";

/** A page that is not built yet, drawn as it will look, from its description in the menu alone. */
export function Planned({ page, plan }: { page: MenuPage; plan: Plan }) {
  const isSettings = plan.parts.some((part) => part.kind === "settings" || part.kind === "switches");
  return (
    <Page
      title={page.title}
      question={page.question}
      mark={<Tag>{phaseName(plan.phase)}</Tag>}
      width={isSettings ? "settings" : "overview"}
    >
      <div className="flex gap-3 rounded-card bg-bg-2 p-4">
        <Lock className="mt-0.5 size-4 shrink-0 text-fg-2" aria-hidden />
        <div className="flex min-w-0 flex-col gap-2">
          {plan.says.map((line) => (
            <p key={line}>{line}</p>
          ))}
          <p className="text-fg-2">This page is not built yet. It shows what will stand here, and nothing on it can be changed.</p>
        </div>
      </div>
      {isSettings ? (
        <SettingsGroups>
          {plan.parts.map((part) => (
            <SettingsGroup key={part.title} title={part.title}>
              <Inside part={part} />
            </SettingsGroup>
          ))}
        </SettingsGroups>
      ) : (
        plan.parts.map((part) => (
          <Box key={part.title} title={part.title}>
            <Inside part={part} />
          </Box>
        ))
      )}
    </Page>
  );
}

function Inside({ part }: { part: Part }) {
  switch (part.kind) {
    case "table":
      return <PlannedTable title={part.title} columns={part.columns} />;
    case "settings":
      return part.rows.map((row) => <LockedSetting key={row.name} row={row} />);
    case "switches":
      return <LockedSwitches title={part.title} columns={part.columns} rows={part.rows} />;
    case "points":
      return (
        <ul className="list-disc space-y-1 pl-5 marker:text-fg-3">
          {part.points.map((point) => (
            <li key={point}>{point}</li>
          ))}
        </ul>
      );
  }
}
