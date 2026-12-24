import type { ReactNode } from "react";

/** Names and values, one under the other. A value that is null does not exist here and is left out. */
export function Facts({ facts }: { facts: [name: string, value: ReactNode][] }) {
  return (
    <dl className="divide-y divide-border-1 rounded-card border border-border-1">
      {facts
        .filter(([, value]) => value !== null)
        .map(([name, value]) => (
          <div key={name} className="grid gap-x-6 px-4 py-2.5 sm:grid-cols-[12rem_1fr]">
            <dt className="text-fg-2">{name}</dt>
            <dd className="min-w-0 wrap-anywhere">{value}</dd>
          </div>
        ))}
    </dl>
  );
}
