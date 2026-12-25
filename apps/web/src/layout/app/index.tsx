import { type ReactNode, useState } from "react";
import type { ServiceError } from "@/lib/api";
import { Drawer } from "@/components/ui/dialog";
import { Header } from "./header";
import { Notice } from "./notice";
import { Search } from "./search";
import { Sidebar } from "./sidebar";
import { OtherVersion } from "./other-version";
import { Stale } from "./stale";

/** The frame around every page: the header, the menu, and the page. `error` says why the numbers are old. */
export function AppLayout({ error, children }: { error: ServiceError | null; children: ReactNode }) {
  const [drawer, setDrawer] = useState(false);
  const [search, setSearch] = useState(false);
  return (
    <>
      <a
        href="#page"
        className="sr-only z-50 rounded-md bg-main px-3 py-2 text-on-main focus:not-sr-only focus:fixed focus:top-2 focus:left-2"
      >
        Skip to the page
      </a>
      <Header onMenu={() => setDrawer(true)} onSearch={() => setSearch(true)} />
      <div className="flex">
        <aside className="sticky top-12 hidden h-[calc(100dvh-3rem)] w-64 shrink-0 flex-col border-r border-border-1 md:flex">
          <Sidebar />
        </aside>
        <main id="page" tabIndex={-1} className="min-w-0 flex-1 outline-none">
          {error && <Stale error={error} />}
          <OtherVersion />
          {children}
        </main>
      </div>
      <Drawer open={drawer} onOpenChange={setDrawer} title="Menu">
        <Sidebar onLeave={() => setDrawer(false)} />
      </Drawer>
      <Search open={search} onOpenChange={setSearch} />
      <Notice />
    </>
  );
}
