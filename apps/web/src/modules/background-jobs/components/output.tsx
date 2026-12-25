import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Part } from "@/components/page";
import { Refusal } from "@/components/refusal";
import { Button } from "@/components/ui/button";
import { asServiceError, type BackgroundJob, backgroundOutput } from "@/lib/api";
import { isOver } from "@/lib/background-state";
import { size } from "@/lib/size";

/** How often the page reads again what the service has brought here. No server is asked for that. */
const AGAIN = 5000;

/** The end of what a job printed. */
export function Output({ line }: { line: BackgroundJob }) {
  const [errors, setErrors] = useState(false);
  const { data, error } = useQuery({
    queryKey: ["background", line.id, "output", errors],
    queryFn: ({ signal }) => backgroundOutput(line.id, errors, signal),
    refetchInterval: isOver(line) ? false : AGAIN,
  });
  return (
    <Part title={errors ? "What it printed as errors" : "What it printed"}>
      <div className="mb-3 flex gap-2">
        <Button aria-pressed={!errors} disabled={!errors} onClick={() => setErrors(false)}>
          Output
        </Button>
        <Button aria-pressed={errors} disabled={errors} onClick={() => setErrors(true)}>
          Errors
        </Button>
      </div>
      {error && <Refusal why={asServiceError(error)} />}
      {data?.is_cut && (
        <p className="mb-2 text-sm text-fg-2">
          This is only the end of {size(data.bytes)}. All of it: anyrig jobs output {line.id}
        </p>
      )}
      {data && data.bytes === 0 && <p className="text-sm text-fg-2">Nothing of it is here yet.</p>}
      {data && data.bytes > 0 && (
        <pre
          tabIndex={0}
          aria-label="What the job printed"
          className="max-h-96 overflow-auto rounded-card border border-border-1 bg-bg-2 p-3 font-mono text-xs"
        >
          {data.text}
        </pre>
      )}
    </Part>
  );
}
