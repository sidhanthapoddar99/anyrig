import { useId } from "react";
import { SettingRow } from "@/components/settings";
import { Input } from "@/components/ui/input";
import type { Row } from "@/lib/api";
import { LockedSwitch } from "./locked-switch";

/** A setting that cannot be changed yet, with the value it will start with. */
export function LockedSetting({ row }: { row: Row }) {
  const id = useId();
  const [starts = ""] = row.starts;
  const isSwitch = starts === "on" || starts === "off";
  return (
    <SettingRow
      id={id}
      title={row.name}
      what={row.what}
      control={
        isSwitch ? (
          <LockedSwitch label={row.name} starts={starts} />
        ) : (
          <Input disabled value={starts} readOnly aria-labelledby={`${id}-title`} aria-describedby={`${id}-what`} className="w-40" />
        )
      }
    />
  );
}
