import { Filter, FilterBar, Find } from "@/components/list/filters";
import type { Server } from "@/lib/api";
import { choices, chosen, matches, NONE } from "@/lib/filter";
import { useFilters } from "@/lib/hooks/use-filters";

const accountOf = (server: Server) => server.account ?? server.profile;

/** The servers that the filters in the address let through. */
export function useFiltered(servers: Server[]): Server[] {
  const { find, account, project } = useFilters().filters;
  return servers.filter(
    (server) =>
      matches(find ?? "", [server.name, server.description, server.server_type, server.region]) &&
      chosen(account, accountOf(server)) &&
      chosen(project, server.project),
  );
}

export function ServerFilters({ servers }: { servers: Server[] }) {
  const { filters, set, clear } = useFilters();
  const active = [filters.find, filters.account, filters.project].some((value) => value !== undefined);
  return (
    <FilterBar active={active} onClear={clear}>
      <Find what="Find by name" value={filters.find} onChange={(value) => set("find", value)} />
      <Filter
        name="Account"
        value={filters.account}
        options={choices(servers.map(accountOf)).map((value) => ({ value, label: value }))}
        onChange={(value) => set("account", value)}
      />
      <Filter
        name="Project"
        value={filters.project}
        options={choices(servers.map((server) => server.project)).map((value) => ({
          value,
          label: value === NONE ? "No project" : value,
        }))}
        onChange={(value) => set("project", value)}
      />
    </FilterBar>
  );
}
