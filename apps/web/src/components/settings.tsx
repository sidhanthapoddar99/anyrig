import type { ReactNode } from "react";

interface GroupProps {
  title: string;
  /** A line under the title. */
  what?: string;
  children: ReactNode;
}

/** A group of settings: its title at the left, its fields at the right, and a thin line above the next one. */
export const SettingsGroup = ({ title, what, children }: GroupProps) => (
  <section className="grid gap-x-7 gap-y-4 border-t border-border-1 py-8 first:border-t-0 first:pt-0 md:grid-cols-[14rem_1fr]">
    <div>
      <h2 className="text-heading">{title}</h2>
      {what && <p className="mt-1 text-fg-2">{what}</p>}
    </div>
    <div className="flex min-w-0 flex-col gap-6">{children}</div>
  </section>
);

/** The groups under each other. They bring their own space. */
export const SettingsGroups = ({ children }: { children: ReactNode }) => <div>{children}</div>;

interface RowProps {
  /** The IDs of the texts, so that the control can point at them. */
  id: string;
  title: string;
  what: string;
  control: ReactNode;
  /** What stands below: where the value comes from, or why it was refused. */
  children?: ReactNode;
}

/** One setting: what it is, the control beside it, and what it means under it. */
export const SettingRow = ({ id, title, what, control, children }: RowProps) => (
  <div className="flex min-w-0 flex-col gap-1">
    <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2">
      <div className="min-w-0 flex-1 basis-56">
        <p id={`${id}-title`}>{title}</p>
        <p id={`${id}-what`} className="text-fg-2">
          {what}
        </p>
      </div>
      {control}
    </div>
    {children}
  </div>
);
