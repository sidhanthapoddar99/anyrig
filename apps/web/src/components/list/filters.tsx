import { ChevronDown, Search, X } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "../ui/button";
import { Input } from "../ui/input";
import { Menu, MenuChoice, MenuChoices, MenuContent, MenuTrigger } from "../ui/menu";

/** The row of filters above a list. `active` shows the button that takes them all away. */
export function FilterBar({ children, active, onClear }: { children: ReactNode; active: boolean; onClear: () => void }) {
  return (
    <div className="flex flex-wrap items-center gap-2" role="search">
      {children}
      {active && (
        <Button look="bare" onClick={onClear}>
          <X aria-hidden />
          Clear
        </Button>
      )}
    </div>
  );
}

interface FindProps {
  value: string | undefined;
  onChange: (value: string | undefined) => void;
  what: string;
}

export function Find({ value, onChange, what }: FindProps) {
  return (
    <div className="relative w-full sm:w-60">
      <Search className="absolute top-1.5 left-2 size-4 text-fg-2" aria-hidden />
      <Input
        type="search"
        aria-label={what}
        placeholder={what}
        value={value ?? ""}
        onChange={(event) => onChange(event.target.value || undefined)}
        className="pl-8"
      />
    </div>
  );
}

/** Stands for "all" inside the menu, because its values are texts. No real value begins like this. */
const ALL = "\u0000all";

interface FilterProps {
  name: string;
  value: string | undefined;
  options: { value: string; label: string }[];
  onChange: (value: string | undefined) => void;
}

/** A button such as "Account: main" that opens its choices. */
export function Filter({ name, value, options, onChange }: FilterProps) {
  const label = value === undefined ? "All" : (options.find((option) => option.value === value)?.label ?? value);
  return (
    <Menu>
      <MenuTrigger asChild>
        <Button className="max-w-full">
          <span className="text-fg-2">{name}</span>
          <span className="truncate">{label}</span>
          <ChevronDown className="text-fg-2" aria-hidden />
        </Button>
      </MenuTrigger>
      <MenuContent align="start">
        <MenuChoices value={value ?? ALL} onValueChange={(next) => onChange(next === ALL ? undefined : next)}>
          <MenuChoice value={ALL}>All</MenuChoice>
          {options.map((option) => (
            <MenuChoice key={option.value} value={option.value}>
              {option.label}
            </MenuChoice>
          ))}
        </MenuChoices>
      </MenuContent>
    </Menu>
  );
}
