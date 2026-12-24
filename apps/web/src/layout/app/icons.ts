import {
  Activity,
  CircleQuestionMark,
  Cloud,
  Database,
  File,
  LayoutDashboard,
  type LucideIcon,
  Network,
  Plug,
  Server,
  Settings,
  SquareTerminal,
  Tags,
  Wallet,
} from "lucide-react";

const ICONS: Record<string, LucideIcon> = {
  overview: LayoutDashboard,
  servers: Server,
  runs: SquareTerminal,
  storage: Database,
  spending: Wallet,
  catalog: Tags,
  accounts: Cloud,
  nodes: Network,
  integrations: Plug,
  settings: Settings,
  health: Activity,
  help: CircleQuestionMark,
};

/** The drawing beside a section. One that this page does not know yet gets a plain one. */
export const iconOf = (section: string): LucideIcon => ICONS[section] ?? File;
