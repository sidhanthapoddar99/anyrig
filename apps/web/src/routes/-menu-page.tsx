import { useMenu } from "@/lib/hooks/use-snapshot";
import { findPage, phaseText } from "@/lib/pages";
import { NotFound } from "@/modules/not-found";
import { Planned } from "@/modules/planned";
import { READY } from "./-ready";

/** The page at an address of the menu: the module that shows it, the plan for it, or neither. */
export function MenuPage({ section, page }: { section?: string; page?: string }) {
  const { sections, phases } = useMenu();
  const place = findPage(sections, section, page);
  if (!place) return <NotFound />;
  const { state } = place.page;
  // The key gives each page a state of its own, also when one module shows two of them.
  const key = `${place.section.id}/${place.page.id}`;
  if (state.is === "planned") return <Planned key={key} page={place.page} plan={state} phase={phaseText(phases, state.phase)} />;
  const Ready = READY[key];
  return Ready ? <Ready key={key} page={place.page} /> : <NotFound />;
}
