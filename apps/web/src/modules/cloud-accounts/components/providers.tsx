import { Badge, Tag } from "@/components/badge";
import { Part } from "@/components/page";
import { useSnapshot } from "@/lib/hooks/use-snapshot";

/** Which providers this version can use, and which of them never started a server on a real account. */
export const Providers = () => (
  <Part title="Providers">
    <ul className="divide-y divide-border-1 rounded-card border border-border-1">
      {useSnapshot().providers.map(({ name, title, built, tried }) => (
        <li key={name} className="flex items-center gap-4 px-4 py-2.5">
          <span className="min-w-0 flex-1">
            {title}
            <code className="block font-mono text-xs text-fg-2">{name}</code>
          </span>
          {!built ? (
            <Tag>Soon</Tag>
          ) : tried ? (
            <Badge tone="good">Works</Badge>
          ) : (
            <Badge tone="warn">Built, never tried for real</Badge>
          )}
        </li>
      ))}
    </ul>
  </Part>
);
