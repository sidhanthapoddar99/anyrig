import { useQueryClient } from "@tanstack/react-query";
import { PageLink } from "@/components/page-link";
import { ChevronsUpDown, Laptop, LogOut, Monitor, Moon, Sun } from "lucide-react";
import { Menu, MenuChoice, MenuChoices, MenuContent, MenuHeading, MenuItem, MenuLine, MenuTrigger } from "@/components/ui/menu";
import { signOut } from "@/lib/hooks/use-service";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { chooseTheme, type Theme, useTheme } from "@/lib/stores/theme";

/** This computer, at the bottom of the menu: the theme, its page, and signing out. */
export function ComputerMenu({ onLeave }: { onLeave?: () => void }) {
  const { computer } = useSnapshot();
  const client = useQueryClient();
  const theme = useTheme();
  return (
    <Menu>
      <MenuTrigger className="flex w-full items-center gap-3 rounded-md p-2 text-left hover:bg-bg-2">
        <Laptop className="size-4 shrink-0 text-fg-2" aria-hidden />
        <span className="min-w-0 flex-1">
          <span className="block truncate">{computer.name}</span>
          <span className="block truncate text-xs text-fg-2">anyrig {computer.version}</span>
        </span>
        <ChevronsUpDown className="size-4 shrink-0 text-fg-2" aria-hidden />
      </MenuTrigger>
      <MenuContent align="start" className="w-60">
        <MenuHeading>Theme</MenuHeading>
        <MenuChoices value={theme} onValueChange={(next) => chooseTheme(next as Theme)}>
          <MenuChoice value="system">
            <Monitor aria-hidden /> System
          </MenuChoice>
          <MenuChoice value="light">
            <Sun aria-hidden /> Light
          </MenuChoice>
          <MenuChoice value="dark">
            <Moon aria-hidden /> Dark
          </MenuChoice>
        </MenuChoices>
        <MenuLine />
        <MenuItem asChild>
          <PageLink to="/nodes/this-computer" onClick={onLeave}>
            <Laptop aria-hidden /> This computer
          </PageLink>
        </MenuItem>
        <MenuItem onSelect={() => signOut(client)}>
          <LogOut aria-hidden /> Sign out
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}
