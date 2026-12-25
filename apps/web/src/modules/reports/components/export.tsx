import { useMutation } from "@tanstack/react-query";
import { useId, useState } from "react";
import { Refusal } from "@/components/refusal";
import { Button } from "@/components/ui/button";
import { Select } from "@/components/ui/select";
import { asServiceError, reportFile } from "@/lib/api";

const ROWS = [
  { value: "groups", label: "the table above" },
  { value: "servers", label: "every server" },
  { value: "kept", label: "everything that is kept" },
  { value: "runs", label: "every command" },
  { value: "days", label: "every day" },
];

/** The browser saves the file, because the service writes nowhere outside its home. */
function save(name: string, content: string) {
  const type = name.endsWith(".json") ? "application/json" : "text/csv";
  const address = URL.createObjectURL(new Blob([content], { type }));
  const link = Object.assign(document.createElement("a"), { href: address, download: name });
  link.click();
  URL.revokeObjectURL(address);
}

/** The same month as a file, in the same order. */
export function Export({ month, by, sort }: { month: string; by: string; sort: string }) {
  const id = useId();
  const [rows, setRows] = useState("groups");
  const file = useMutation({
    mutationFn: (format: string) => reportFile({ month, by, sort, rows, format }),
    onSuccess: ({ name, content }) => save(name, content),
  });
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <span id={id} className="text-fg-2">
          One line for
        </span>
        <Select labelledBy={id} value={rows} options={ROWS} onChange={setRows} />
        {["csv", "json"].map((format) => (
          <Button key={format} disabled={file.isPending} onClick={() => file.mutate(format)}>
            Save as {format.toUpperCase()}
          </Button>
        ))}
      </div>
      {rows === "runs" && (
        <p className="text-warn">This file holds every command line, and one can hold a secret. Look at it before you pass it on.</p>
      )}
      <Refusal why={file.error ? asServiceError(file.error) : null} />
    </div>
  );
}
