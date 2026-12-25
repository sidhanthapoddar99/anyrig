import { useState } from "react";
import { DAYS, KeptQuestion, Text } from "@/components/act/kept-question";
import { Button } from "@/components/ui/button";
import { Select } from "@/components/ui/select";
import type { Kept } from "@/lib/api";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { readDays } from "@/lib/kept-state";

/** Keeps one longer, or deletes it. */
export function Acts({ one }: { one: Kept }) {
  const [open, setOpen] = useState<"keep" | "delete" | null>(null);
  const [text, setText] = useState("30");
  const days = readDays(text);
  const { id, what, name } = one;
  if (!one.open) return null;
  return (
    <div className="relative z-10 flex flex-wrap gap-2">
      <Button onClick={() => setOpen("keep")}>Keep longer</Button>
      <Button onClick={() => setOpen("delete")}>Delete</Button>
      {open === "keep" && (
        <KeptQuestion
          title={`Keep ${name} longer`}
          yes="Keep it"
          act={days === null ? null : { act: "keep", what, id, days }}
          onNo={() => setOpen(null)}
        >
          <Text id="kept-days" label={DAYS} value={text} onChange={setText} />
        </KeptQuestion>
      )}
      {open === "delete" && (
        <KeptQuestion title={`Delete ${what} ${name}`} yes="Delete it" act={{ act: "delete", what, id }} onNo={() => setOpen(null)} />
      )}
    </div>
  );
}

const USES = [
  { value: "files", label: "Data and results" },
  { value: "saves", label: "Saves of jobs" },
];

/** A bucket that only its account can read. */
export function MakeBucket() {
  const { accounts } = useSnapshot();
  const first = accounts.find((account) => account.default) ?? accounts[0];
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [account, setAccount] = useState(first?.name ?? "");
  const [use, setUse] = useState("files");
  const [text, setText] = useState("30");
  const [most, setMost] = useState("10");
  const days = readDays(text);
  const gib = /^[1-9]\d{0,5}$/.test(most.trim()) ? Number(most) : null;
  const isWhole = name.trim() !== "" && days !== null && gib !== null;
  if (!first) return null;
  return (
    <>
      <Button look="main" onClick={() => setOpen(true)}>
        New bucket
      </Button>
      {open && (
        <KeptQuestion
          title="Make a bucket"
          yes="Make it"
          act={
            isWhole
              ? {
                  act: "make-bucket",
                  name: name.trim(),
                  account,
                  region: null,
                  use_for: use === "saves" ? "saves" : "files",
                  days,
                  most_gib: gib,
                }
              : null
          }
          onNo={() => setOpen(false)}
        >
          <div className="flex flex-col gap-3">
            <Text id="kept-name" label="Name" value={name} onChange={setName} />
            <div>
              <span id="kept-account" className="mb-1.5 block">
                Account
              </span>
              <Select
                labelledBy="kept-account"
                value={account}
                options={accounts.map((one) => ({ value: one.name, label: one.name }))}
                onChange={setAccount}
              />
            </div>
            <div>
              <span id="kept-use" className="mb-1.5 block">
                What it is for
              </span>
              <Select labelledBy="kept-use" describedBy="kept-use-says" value={use} options={USES} onChange={setUse} />
              <p id="kept-use-says" className="mt-1.5 text-xs text-fg-2">
                {use === "saves"
                  ? "anyrig deletes the files and the bucket at its date."
                  : "No date ever deletes it. anyrig tells you when the date comes."}
              </p>
            </div>
            <Text id="kept-most" label="The most GiB that will lie in it" value={most} onChange={setMost} />
            <Text id="kept-days" label={DAYS} value={text} onChange={setText} />
          </div>
        </KeptQuestion>
      )}
    </>
  );
}
