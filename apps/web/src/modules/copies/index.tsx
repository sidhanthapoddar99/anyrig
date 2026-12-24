import { FolderSync, SearchX } from "lucide-react";
import { Empty } from "@/components/empty";
import { Copies, DIRECTION } from "@/components/list/copies";
import { Filter, FilterBar, Find } from "@/components/list/filters";
import { Page } from "@/components/page";
import { Button } from "@/components/ui/button";
import { chosen, matches } from "@/lib/filter";
import { useFilters } from "@/lib/hooks/use-filters";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import type { PageProps } from "@/lib/page-props";

const DIRECTIONS = Object.entries(DIRECTION).map(([value, label]) => ({ value, label }));

/** Every copy of files between this computer and a server. */
export function CopiesPage({ page }: PageProps) {
  const { copies } = useSnapshot();
  const { filters, set, clear } = useFilters();
  const { find, direction } = filters;
  const shown = copies.filter(
    (copy) => matches(find ?? "", [copy.from, copy.to, copy.server_name]) && chosen(direction, copy.direction),
  );
  if (copies.length === 0) {
    return (
      <Page title={page.title} question={page.question}>
        <Empty icon={FolderSync} title="Nothing was copied">
          Files that go to a server or come from one show here.
        </Empty>
      </Page>
    );
  }
  return (
    <Page title={page.title} question={page.question}>
      <div className="flex flex-col gap-4">
        <FilterBar active={find !== undefined || direction !== undefined} onClear={clear}>
          <Find what="Find a path or a server" value={find} onChange={(value) => set("find", value)} />
          <Filter name="Direction" value={direction} options={DIRECTIONS} onChange={(value) => set("direction", value)} />
        </FilterBar>
        {shown.length > 0 ? (
          <Copies copies={shown} />
        ) : (
          <Empty icon={SearchX} title="No copy fits" action={<Button onClick={clear}>Clear the filters</Button>} />
        )}
      </div>
    </Page>
  );
}
