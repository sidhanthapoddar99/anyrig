import { useMutation } from "@tanstack/react-query";
import { type Column, DataTable } from "@/components/list/data-table";
import { Refusal } from "@/components/refusal";
import { Button } from "@/components/ui/button";
import { asServiceError, type Credit, removeCredit } from "@/lib/api";
import { joined } from "@/lib/joined";
import { say } from "@/lib/stores/notice";
import { length } from "@/lib/time";

interface Row extends Credit {
  account: string;
}

interface Props {
  rows: Row[];
  onChanged: () => void;
}

/** Every credit with its last day. The dollars of another unit stand in one text with their rate. */
export function CreditTable({ rows, onChanged }: Props) {
  const remove = useMutation({
    mutationFn: removeCredit,
    onSuccess: ({ says }) => {
      say(says);
      onChanged();
    },
  });
  const columns: Column<Row>[] = [
    {
      head: "Credit",
      cell: (one) => (
        <>
          {one.name}
          <span className="block text-xs text-fg-2">{one.account}</span>
        </>
      ),
    },
    {
      head: "Left",
      cell: (one) => (
        <>
          {one.at_most && "at most "}
          {one.left.text}
          {one.first && <span className="block text-xs text-fg-2">of {one.first.text}</span>}
        </>
      ),
    },
    {
      head: "Expires",
      cell: (one) => (
        <>
          {one.state !== "live" && <span className="block text-fg-2">{one.state.replaceAll("-", " ")}</span>}
          {joined(one.expires_text)}
          {one.expiring && <span className="block text-xs text-fg-2">{one.expiring.text} of it</span>}
        </>
      ),
    },
    {
      head: "Lasts, as it is used now",
      number: true,
      cell: (one) => (one.lasts_seconds === null ? "–" : length(one.lasts_seconds * 1000)),
    },
    { head: "Used for", cell: (one) => one.only_for.join(", ") || "everything" },
    {
      head: "From",
      cell: (one) =>
        one.source === "provider" ? (
          "the provider"
        ) : (
          <span className="flex flex-wrap items-center gap-2">
            typed in
            <Button disabled={remove.isPending} onClick={() => remove.mutate(one.id)} aria-label={`Remove ${one.name}`}>
              Remove
            </Button>
          </span>
        ),
    },
  ];
  return (
    <>
      <DataTable label="Credits" columns={columns} rows={rows} rowId={(one) => `${one.account} ${one.id}`} needs="much" />
      {remove.error && <Refusal why={asServiceError(remove.error)} />}
    </>
  );
}
