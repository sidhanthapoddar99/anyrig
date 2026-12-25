// Where a page is, and what the menu says about it.
import type { Page, Section } from "./api";

export interface Place {
  section: Section;
  page: Page;
}

/** The address of a page. The first page of all stands at the root. */
export const addressOf = (section: Pick<Section, "id">, page: Pick<Page, "id">) =>
  section.id === "overview" ? "/" : `/${section.id}/${page.id}`;

/** Finds a page as the program does: a section alone means its first page, and nothing means the first of all. */
export function findPage(menu: Section[], section?: string, page?: string): Place | null {
  const found = section === undefined ? menu[0] : menu.find((one) => one.id === section);
  const its = page === undefined ? found?.pages[0] : found?.pages.find((one) => one.id === page);
  return found && its ? { section: found, page: its } : null;
}

/**
 * The place in the menu that an address belongs to. A server, a run, a piece of work, a fleet and a model
 * have addresses of their own, and a server that is gone belongs to the past ones.
 */
export function placeOf(menu: Section[], address: string, isGone: (server: string) => boolean): Place | null {
  const [section, page] = address.split("/").filter(Boolean);
  if (section === "server") return findPage(menu, "servers", page && isGone(page) ? "past" : "running");
  if (section === "run") return findPage(menu, "runs");
  if (section === "job") return findPage(menu, "servers", "running");
  if (section === "fleet") return findPage(menu, "servers", "fleets");
  if (section === "model") return findPage(menu, "servers", "models");
  return findPage(menu, section, page);
}

const isPlanned = (page: Page) => page.state.is === "planned";

/** Whether nothing in a section works yet. */
export const allPlanned = (section: Section) => section.pages.every(isPlanned);
export { isPlanned };

/** A phase of the work as a person reads it: `Phase 6 · multi node`. The names come with the menu, phase 1 first. */
export function phaseText(phases: string[], phase: number): string {
  const name = phases[phase - 1];
  return name ? `Phase ${phase} · ${name}` : `Phase ${phase}`;
}
