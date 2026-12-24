import { Confirm } from "@/components/ui/dialog";
import type { Field } from "@/lib/api";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { valueText } from "@/lib/setting-text";
import { removalText } from "../functions/removal";

interface Props {
  field: Field;
  asked: boolean;
  /** The value it would get. Null is no cap at all. */
  next: unknown;
  onYes: () => void;
  onNo: () => void;
}

/** Asks before a cap is raised or removed, and says what that means. */
export function CapQuestion({ field, asked, next, onYes, onNo }: Props) {
  const { limits } = useSnapshot();
  const isMoney = field.is === "dollars";
  const removes = next === null;
  return (
    <Confirm
      open={asked}
      title={removes ? "Remove this cap?" : "Raise this cap?"}
      yes={removes ? "Remove the cap" : "Raise the cap"}
      onYes={onYes}
      onNo={onNo}
    >
      {(removes && removalText(field.key, limits)) || (
        <>
          {field.title}: now {valueText(field.value, isMoney)}, then {removes ? "no limit" : valueText(next, isMoney)}.{" "}
          {isMoney ? "anyrig may then spend more than it may now." : "A server may then run longer, and cost more."}
        </>
      )}
    </Confirm>
  );
}
