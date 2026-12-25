import { PageLink } from "@/components/page-link";
import { Bell, CircleQuestionMark, Menu, Search } from "lucide-react";
import { Logo } from "@/components/logo";
import { Button, buttonLook } from "@/components/ui/button";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { count } from "@/lib/utils";
import { WorkMark } from "./work-mark";

/** Over the full width: the name, the search, help, and a bell with a dot when something needs a person. */
export function Header({ onMenu, onSearch }: { onMenu: () => void; onSearch: () => void }) {
  const problems = useSnapshot().problems.length;
  return (
    <header className="sticky top-0 z-30 flex h-12 items-center gap-2 border-b border-border-1 bg-bg-1 px-3">
      <div className="flex flex-1 items-center gap-1">
        <Button look="bare" shape="icon" className="md:hidden" onClick={onMenu} aria-label="Open the menu">
          <Menu aria-hidden />
        </Button>
        <PageLink to="/" className="flex items-center gap-2 rounded-md px-1 text-heading">
          <Logo className="size-6" />
          anyrig
        </PageLink>
      </div>
      <Button
        onClick={onSearch}
        aria-label="Search"
        aria-keyshortcuts="Control+K /"
        className="w-md justify-start text-fg-2 max-md:w-7 max-md:justify-center max-md:border-transparent max-md:px-0"
      >
        <Search aria-hidden />
        <span className="flex-1 text-left max-md:hidden">Search</span>
        <kbd className="font-sans text-xs max-md:hidden">Ctrl K</kbd>
      </Button>
      <div className="flex items-center justify-end gap-1 md:flex-1">
        <WorkMark />
        <PageLink to="/help/help" className={buttonLook({ look: "bare", shape: "icon" })} aria-label="Help">
          <CircleQuestionMark aria-hidden />
        </PageLink>
        <PageLink
          to="/health/problems"
          className={buttonLook({ look: "bare", shape: "icon", className: "relative" })}
          aria-label={problems ? count(problems, "problem") : "No problems"}
        >
          <Bell aria-hidden />
          {problems > 0 && (
            <span className="absolute top-1 right-1 size-2 rounded-full bg-bad ring-2 ring-bg-1" aria-hidden />
          )}
        </PageLink>
      </div>
    </header>
  );
}
