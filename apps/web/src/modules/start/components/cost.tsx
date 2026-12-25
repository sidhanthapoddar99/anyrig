import { Card } from "@/components/card";
import { Quoted } from "@/components/quoted";
import { Refusal } from "@/components/refusal";
import { Button } from "@/components/ui/button";
import type { ServiceError } from "@/lib/api";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { capPlaces, START } from "@/lib/quote";
import { isField, type StartForm } from "@/lib/start-fields";
import { accountOf } from "../functions/left-out";
import type { Price } from "../functions/use-price";

interface Props {
  form: StartForm;
  price: Price;
  /** Why the last start was not taken on. The same one can be sent again. */
  refused: ServiceError | null;
  sending: boolean;
}

/** What it costs, when it ends and what is left then. The button works only when all of it is known. */
export function Cost({ form, price: { quote, wrong, fresh }, refused, sending }: Props) {
  const snapshot = useSnapshot();
  const account = accountOf(snapshot, form.account)?.name ?? null;
  const ready = fresh && quote !== null;
  const why = refused ?? wrong;
  const says = sending
    ? "Starting"
    : ready
      ? "You see all of it once more before it starts."
      : !fresh
        ? "Working out the price"
        : wrong
          ? "Refused, see why."
          : "Choose a type first.";
  return (
    <Card className="@3xl:sticky @3xl:top-16">
      <h2 className="mb-3 text-heading">What it costs</h2>
      <Quoted facts={quote?.facts ?? null} places={[...START, ...capPlaces(snapshot.limits, account, snapshot.project?.name ?? null)]} fresh={ready} />
      <Button look="main" type="submit" disabled={!ready || sending} className="mt-4 w-full">
        Start it
      </Button>
      {/* The last thing on the card, so a long sentence moves nothing. */}
      <p className="mt-2 text-xs text-fg-2" role="status">
        {says}
      </p>
      {ready && quote.same_name && <p className="mt-2 text-warn wrap-anywhere">{quote.same_name}</p>}
      {why && !isField(why.field) && (
        <div className="mt-2">
          <Refusal why={why} />
        </div>
      )}
    </Card>
  );
}
