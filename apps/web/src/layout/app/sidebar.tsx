import { useRouterState } from "@tanstack/react-router";
import { useState } from "react";
import { useMenu, useSnapshot } from "@/lib/hooks/use-snapshot";
import { placeOf } from "@/lib/pages";
import { CapLine } from "./cap-line";
import { ComputerMenu } from "./computer-menu";
import { MainMenu } from "./main-menu";
import { SubMenu } from "./sub-menu";

/** The menu. A section with several pages opens a menu of its own, with a way back. */
export function Sidebar({ onLeave }: { onLeave?: () => void }) {
  const { sections: menu } = useMenu();
  const { servers, problems } = useSnapshot();
  const address = useRouterState({ select: (state) => state.location.pathname });
  const here = placeOf(menu, address, (id) => servers.some((server) => server.id === id && !server.open));
  // Where the person went back to the main menu. Any other section opens its own menu again.
  const [left, setLeft] = useState<string | null>(null);
  const badges: Record<string, number> = {
    servers: servers.filter((server) => server.open).length,
    health: problems.length,
  };
  const inside = here && here.section.pages.length > 1 && left !== here.section.id;
  return (
    <>
      <nav aria-label="Pages" className="min-h-0 flex-1 overflow-y-auto px-2 py-3">
        {inside ? (
          <SubMenu
            section={here.section}
            current={here.page}
            badge={badges[here.section.id] ?? 0}
            onBack={() => setLeft(here.section.id)}
            onLeave={onLeave}
          />
        ) : (
          <MainMenu
            menu={menu}
            current={here?.section}
            badges={badges}
            onOpen={(section) => {
              setLeft(null);
              if (section.pages.length === 1) onLeave?.();
            }}
          />
        )}
      </nav>
      <div className="border-t border-border-1 p-2">
        <CapLine onLeave={onLeave} />
        <ComputerMenu onLeave={onLeave} />
      </div>
    </>
  );
}
