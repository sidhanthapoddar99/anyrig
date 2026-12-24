import type { Page } from "./api";

/** What every page that works gets: its own entry in the menu, with its title and its question. */
export interface PageProps {
  page: Page;
}
