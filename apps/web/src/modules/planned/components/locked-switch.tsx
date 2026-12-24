import { Switch } from "@/components/ui/switch";

/** A switch that cannot be used yet, with its state as a word. One that will never be on is only that word. */
export const LockedSwitch = ({ label, starts }: { label: string; starts: string }) => (
  <span className="inline-flex items-center gap-2 text-fg-2">
    {starts === "on" || starts === "off" ? (
      <>
        <Switch disabled checked={starts === "on"} aria-label={label} />
        <span className="w-6">{starts}</span>
      </>
    ) : (
      starts
    )}
  </span>
);
