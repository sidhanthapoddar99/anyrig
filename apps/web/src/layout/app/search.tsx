import { useNavigate } from "@tanstack/react-router";
import { Command } from "cmdk";
import { Server } from "lucide-react";
import { useEffect } from "react";
import { Badge, Tag } from "@/components/badge";
import { Moment } from "@/components/moment";
import { TopDialog } from "@/components/ui/dialog";
import { matches } from "@/lib/filter";
import { useMenu, useSnapshot } from "@/lib/hooks/use-snapshot";
import { addressOf, isPlanned } from "@/lib/pages";
import { serverSays } from "@/lib/server-state";
import { useNow } from "@/lib/stores/clock";
import { iconOf } from "./icons";

const ROW = "flex min-h-9 cursor-pointer items-center gap-3 rounded-md px-2 py-1.5 data-[selected=true]:bg-bg-3 [&>svg]:size-4 [&>svg]:shrink-0 [&>svg]:text-fg-2";
const GROUP = "px-2 py-1 [&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-xs [&_[cmdk-group-heading]]:text-fg-2";

const isTyping = (target: EventTarget | null) =>
  target instanceof HTMLElement && (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName));

/** The name counts more than the question. The value is an address or an ID, so it says nothing to a person. */
const rank = (_value: string, find: string, [name = "", ...rest]: string[] = []) => {
  if (matches(find, [name])) return 1;
  return matches(find, [name, ...rest]) ? 0.5 : 0;
};

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

/** Every page by its name and its question, and every server by its name. Ctrl K or the slash key opens it. */
export function Search({ open, onOpenChange }: Props) {
  useEffect(() => {
    const press = (event: KeyboardEvent) => {
      const ctrlK = event.key.toLowerCase() === "k" && (event.ctrlKey || event.metaKey);
      const slash = event.key === "/" && !event.ctrlKey && !event.metaKey && !event.altKey && !isTyping(event.target);
      if (!ctrlK && !slash) return;
      event.preventDefault();
      onOpenChange(true);
    };
    addEventListener("keydown", press);
    return () => removeEventListener("keydown", press);
  }, [onOpenChange]);
  return (
    <TopDialog open={open} onOpenChange={onOpenChange} title="Search">
      <Results onDone={() => onOpenChange(false)} />
    </TopDialog>
  );
}

function Results({ onDone }: { onDone: () => void }) {
  const { sections: menu } = useMenu();
  const { servers } = useSnapshot();
  const now = useNow();
  const navigate = useNavigate();
  const go = (to: string) => {
    onDone();
    void navigate({ to });
  };
  return (
    <Command label="Search" filter={rank}>
      <Command.Input
        placeholder="Find a page or a server"
        className="h-12 w-full border-b border-border-1 bg-transparent px-4 outline-none placeholder:text-fg-2"
      />
      <Command.List className="max-h-[min(24rem,60dvh)] overflow-y-auto py-1">
        <Command.Empty className="px-4 py-8 text-center text-fg-2">No page and no server has that name.</Command.Empty>
        <Command.Group heading="Pages" className={GROUP}>
          {menu.flatMap((section) =>
            section.pages.map((page) => {
              const Icon = iconOf(section.id);
              const to = addressOf(section, page);
              return (
                <Command.Item
                  key={to}
                  value={to}
                  keywords={[`${section.title} ${page.title}`, page.question]}
                  onSelect={() => go(to)}
                  className={ROW}
                >
                  <Icon aria-hidden />
                  <span className="min-w-0 flex-1">
                    <span className="block">
                      {section.pages.length > 1 && <span className="text-fg-2">{section.title} / </span>}
                      {page.title}
                    </span>
                    <span className="block truncate text-xs text-fg-2">{page.question}</span>
                  </span>
                  {isPlanned(page) && <Tag>Soon</Tag>}
                </Command.Item>
              );
            }),
          )}
        </Command.Group>
        {servers.length > 0 && (
          <Command.Group heading="Servers" className={GROUP}>
            {servers.map((server) => {
              const says = serverSays(server, now);
              return (
                <Command.Item
                  key={server.id}
                  value={server.id}
                  keywords={[server.name]}
                  onSelect={() => go(`/server/${server.id}`)}
                  className={ROW}
                >
                  <Server aria-hidden />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate">{server.name}</span>
                    {/* Servers often share a name, so this line tells them apart and is never cut. */}
                    <span className="flex flex-wrap gap-x-2 text-xs text-fg-2">
                      <span>
                        {server.started_at ? "Started" : "Asked for"} <Moment at={server.started_at ?? server.created_at} />
                      </span>
                      <span className="max-w-full truncate">{server.server_type}</span>
                    </span>
                  </span>
                  <Badge tone={says.tone}>{says.label}</Badge>
                </Command.Item>
              );
            })}
          </Command.Group>
        )}
      </Command.List>
    </Command>
  );
}
