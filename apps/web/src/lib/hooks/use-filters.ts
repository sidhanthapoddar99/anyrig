import { useNavigate, useSearch } from "@tanstack/react-router";

/** The filters of a list. They stand in the address, so a reload and the back button keep them. */
export function useFilters() {
  const filters: Record<string, string | undefined> = useSearch({ strict: false });
  const navigate = useNavigate();
  /** Sets one filter, or removes it with undefined. */
  const set = (name: string, value: string | undefined) =>
    void navigate({
      to: ".",
      search: (old: Record<string, string | undefined>) => ({ ...old, [name]: value }),
      replace: true,
    });
  const clear = () => void navigate({ to: ".", search: {}, replace: true });
  return { filters, set, clear };
}
