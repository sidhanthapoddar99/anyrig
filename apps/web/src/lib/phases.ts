// What each phase of the work is called, for the mark on a planned page.
const PHASES: Record<number, string> = {
  1: "single node",
  2: "cloud infra 2",
  3: "billing and analytics",
  4: "security and checks",
  5: "integrations",
  6: "multi node",
};

export function phaseName(phase: number): string {
  const name = PHASES[phase];
  return name ? `Phase ${phase} · ${name}` : `Phase ${phase}`;
}
