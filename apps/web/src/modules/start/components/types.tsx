import { useQuery } from "@tanstack/react-query";
import { Command } from "cmdk";
import { useState } from "react";
import { Refusal } from "@/components/refusal";
import { Button } from "@/components/ui/button";
import { TopDialog } from "@/components/ui/dialog";
import { asServiceError, offers } from "@/lib/api";
import { matches } from "@/lib/filter";
import { CAPACITIES, type StartForm } from "@/lib/start-fields";
import { changeForm } from "@/lib/stores/start-form";

/** As many as somebody looks through. The letters find the others. */
const MOST = 200;

/** A button that opens the types which this account can have in this region, cheapest first. */
export function Types({ form }: { form: StartForm }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button onClick={() => setOpen(true)}>See all</Button>
      <TopDialog open={open} onOpenChange={setOpen} title="The types of server that there are">
        <List form={form} onDone={() => setOpen(false)} />
      </TopDialog>
    </>
  );
}

function List({ form: { account, region }, onDone }: { form: StartForm; onDone: () => void }) {
  const [find, setFind] = useState("");
  const { data, error } = useQuery({
    queryKey: ["offers", account, region],
    queryFn: ({ signal }) => offers({ account, region }, signal),
    staleTime: 60_000,
  });
  const found = (data ?? []).filter((one) => matches(find, [one.server_type, CAPACITIES[one.capacity]]));
  return (
    <Command label="Types of server" shouldFilter={false}>
      <Command.Input
        value={find}
        onValueChange={setFind}
        placeholder="Find a type"
        className="h-12 w-full border-b border-border-1 bg-transparent px-4 outline-none placeholder:text-fg-2"
      />
      <Command.List className="h-[min(24rem,60dvh)] overflow-y-auto p-2">
        {found.slice(0, MOST).map(({ server_type, capacity, price }) => (
          <Command.Item
            key={`${server_type} ${capacity}`}
            value={`${server_type} ${capacity}`}
            onSelect={() => {
              changeForm({ server_type, capacity });
              onDone();
            }}
            className="flex min-h-9 cursor-pointer items-center gap-3 rounded-md px-2 data-[selected=true]:bg-bg-3"
          >
            <span className="min-w-0 flex-1 truncate">{server_type}</span>
            <span className="text-fg-2">{CAPACITIES[capacity]}</span>
            <span className="min-w-20 text-right tabular-nums">{price}</span>
          </Command.Item>
        ))}
        {found.length > MOST && <p className="px-2 py-2 text-fg-2">{found.length - MOST} more. Type a part of the name.</p>}
        {error ? (
          <div className="px-2 py-6">
            <Refusal why={asServiceError(error)} />
            <p className="mt-1 text-fg-2">Any type can be typed into the form.</p>
          </div>
        ) : (
          found.length === 0 && (
            <p className="px-2 py-6 text-center text-fg-2" role="status">
              {data ? "The account has none with these letters there." : "Asking what there is"}
            </p>
          )
        )}
      </Command.List>
    </Command>
  );
}
