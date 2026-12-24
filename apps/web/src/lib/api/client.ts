// The one place that calls the service. Every answer has the same envelope: a schema number, and either
// a result or an error with its cause, one sentence and the fix. It is checked here, so the rest of the
// app never sees a shape it does not know.
import { z } from "zod";

/** The newest envelope this page understands. */
const SCHEMA = 1;

const success = z.object({ schema: z.literal(SCHEMA), ok: z.literal(true), result: z.unknown() });

const failure = z.object({
  ok: z.literal(false),
  error: z.object({ cause: z.string(), message: z.string(), fix: z.string() }),
});

/** A refusal by the service, or no readable answer from it. `cause` is stable; the texts are for people. */
export class ServiceError extends Error {
  readonly cause: string;
  readonly fix: string;

  constructor(cause: string, message: string, fix: string) {
    super(message);
    this.name = "ServiceError";
    this.cause = cause;
    this.fix = fix;
  }
}

const unreadable = () =>
  new ServiceError("unreadable-answer", "The anyrig service gave an answer this page cannot read.", "Reload the page. If it stays, update anyrig.");

/** Read one address of the service and check its result against `result`. */
export async function get<T>(path: `/api/${string}`, result: z.ZodType<T>, signal?: AbortSignal): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, { signal, headers: { accept: "application/json" } });
  } catch (error) {
    if (signal?.aborted) throw error;
    throw new ServiceError("no-answer", "The anyrig service does not answer.", "Start it with: anyrig serve");
  }
  const body: unknown = await response.json().catch(() => undefined);
  if (z.object({ schema: z.number().gt(SCHEMA) }).safeParse(body).success) {
    throw new ServiceError("newer-schema", "The anyrig service is newer than this page.", "Reload the page.");
  }
  const refused = failure.safeParse(body);
  if (refused.success) {
    const { cause, message, fix } = refused.data.error;
    throw new ServiceError(cause, message, fix);
  }
  const answer = success.safeParse(body);
  const checked = answer.success ? result.safeParse(answer.data.result) : undefined;
  if (!checked?.success) throw unreadable();
  return checked.data;
}
