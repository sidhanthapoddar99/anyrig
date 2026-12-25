import { useId } from "react";
import { useNow } from "@/lib/stores/clock";
import { lastMonths } from "@/lib/months";
import { Select } from "./ui/select";

interface Props {
  value: string;
  onChange: (month: string) => void;
}

/** One of the last twelve months. An empty value is the one that runs now. */
export function MonthSelect({ value, onChange }: Props) {
  const id = useId();
  const months = lastMonths(useNow());
  return (
    <div className="flex items-center gap-2">
      <span id={id} className="text-fg-2">
        Month
      </span>
      <Select labelledBy={id} value={value || (months[0]?.value ?? "")} options={months} onChange={onChange} />
    </div>
  );
}
