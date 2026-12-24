import { ChevronRight } from "lucide-react";
import { Tag } from "@/components/badge";
import type { Section } from "@/lib/api";
import { addressOf, allPlanned } from "@/lib/pages";
import { iconOf } from "./icons";
import { badgeWord, MenuRow, RowBadge } from "./menu-row";

interface Props {
  menu: Section[];
  current: Section | undefined;
  badges: Record<string, number>;
  onOpen: (section: Section) => void;
}

/** Every section under its heading. */
export function MainMenu({ menu, current, badges, onOpen }: Props) {
  const groups = [...new Set(menu.map((section) => section.group))];
  return groups.map((group) => (
    <div key={group} className="mb-4">
      {group && <h2 className="px-2 pb-1 text-xs text-fg-2">{group}</h2>}
      <ul className="flex flex-col gap-0.5">
        {menu
          .filter((section) => section.group === group)
          .map((section) => {
            const Icon = iconOf(section.id);
            const [first] = section.pages;
            return (
              <li key={section.id}>
                <MenuRow
                  to={first ? addressOf(section, first) : "/"}
                  current={section.id === current?.id}
                  onClick={() => onOpen(section)}
                >
                  <Icon aria-hidden />
                  <span className="min-w-0 flex-1 truncate">{section.title}</span>
                  {allPlanned(section) && <Tag>Soon</Tag>}
                  <RowBadge number={badges[section.id] ?? 0} what={badgeWord(section.id)} />
                  {section.pages.length > 1 && <ChevronRight aria-hidden />}
                </MenuRow>
              </li>
            );
          })}
      </ul>
    </div>
  ));
}
