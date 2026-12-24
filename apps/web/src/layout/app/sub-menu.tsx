import { ArrowLeft } from "lucide-react";
import { Tag } from "@/components/badge";
import { Button } from "@/components/ui/button";
import type { Page, Section } from "@/lib/api";
import { addressOf, isPlanned } from "@/lib/pages";
import { badgeWord, MenuRow, RowBadge } from "./menu-row";

interface Props {
  section: Section;
  current: Page;
  /** Shown at the first page, which is the one it counts for. */
  badge: number;
  onBack: () => void;
  onLeave?: () => void;
}

/** The pages of one section, with the way back above them. */
export function SubMenu({ section, current, badge, onBack, onLeave }: Props) {
  return (
    <>
      <div className="mb-2 flex h-9 items-center">
        <Button look="bare" shape="icon" onClick={onBack} aria-label="Back to the whole menu">
          <ArrowLeft aria-hidden />
        </Button>
        <h2 className="flex-1 pr-7 text-center">{section.title}</h2>
      </div>
      <ul className="flex flex-col gap-0.5">
        {section.pages.map((page, place) => (
          <li key={page.id}>
            <MenuRow to={addressOf(section, page)} current={page.id === current.id} onClick={onLeave}>
              <span className="min-w-0 flex-1 truncate">{page.title}</span>
              {isPlanned(page) && <Tag>Soon</Tag>}
              {place === 0 && <RowBadge number={badge} what={badgeWord(section.id)} />}
            </MenuRow>
          </li>
        ))}
      </ul>
    </>
  );
}
