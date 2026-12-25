import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { Refusal } from "@/components/refusal";
import { Input } from "@/components/ui/input";
import { Question } from "@/components/ui/question";
import { asServiceError, type BackgroundJob, stopBackgroundJob } from "@/lib/api";
import { endOfId } from "@/lib/background-state";

interface Props {
  line: BackgroundJob;
  onDone: () => void;
  onNo: () => void;
}

/** Asks for the end of the ID, because a click alone ends no work. */
export function Stop({ line, onDone, onNo }: Props) {
  const [typed, setTyped] = useState("");
  const { error, isPending, mutate } = useMutation({
    mutationFn: () => stopBackgroundJob(line.id, typed),
    onSuccess: onDone,
  });
  const wanted = endOfId(line.id);
  return (
    <Question
      title={`Stop ${line.name}`}
      yes={isPending ? "Stopping" : "Stop now"}
      ready={typed.trim().toUpperCase() === wanted.toUpperCase()}
      sending={isPending}
      onYes={() => mutate()}
      onNo={onNo}
    >
      <p className="text-fg-2">
        The command and everything that it started ends on the server, and it never begins again. What it printed until
        then stays.
      </p>
      <div>
        <label htmlFor="stop-job" className="block">
          Type {wanted} to stop it
        </label>
        <Input
          id="stop-job"
          className="mt-1.5 max-w-40"
          autoComplete="off"
          value={typed}
          onChange={(event) => setTyped(event.target.value)}
        />
      </div>
      {error && <Refusal why={asServiceError(error)} />}
    </Question>
  );
}
