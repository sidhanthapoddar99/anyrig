// The one place that calls the service. Every answer has the same envelope: a schema number, and either
// a result or an error with its cause, one sentence and the fix. It is checked here, so the rest of the
// app never sees a shape it does not know.
import { z } from "zod";
import { forgetToken, token } from "./session";

// zod would compile its checks into code while the page runs, and the service allows no such code.
z.config({ jitless: true });

/** The one envelope this page understands. */
const SCHEMA = 1;

const success = z.object({ schema: z.literal(SCHEMA), ok: z.literal(true), result: z.unknown() });

const refusal = z.object({ cause: z.string(), message: z.string(), fix: z.string() });
export type Refusal = z.infer<typeof refusal>;
export { refusal };

const failure = z.object({ schema: z.literal(SCHEMA), ok: z.literal(false), error: refusal });

/**
 * A refusal by the service, or no readable answer from it. `cause` is stable; the texts are for people.
 * Beside the service's own causes there are `signed-out`, `no-answer`, `not-kept`,
 * `unreadable-answer`, `newer-schema` and `older-schema`.
 */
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

/** Any error as something a person can read. */
export function asServiceError(error: unknown): ServiceError {
  if (error instanceof ServiceError) return error;
  return new ServiceError("internal", "Something went wrong on this page", "Reload the page");
}

export const signedOut = () =>
  new ServiceError("signed-out", "This page is not signed in", "Open the link that anyrig serve prints");

const noAnswer = () => new ServiceError("no-answer", "The anyrig service does not answer", "Start it with: anyrig serve");

const unreadable = () =>
  new ServiceError(
    "unreadable-answer",
    "The anyrig service gave an answer this page cannot read",
    "If it stays after a reload, update anyrig",
  );

type Path = `/api/${string}`;

interface Ask<T> {
  path: Path;
  result: z.ZodType<T>;
  /** Sent as JSON with POST. Without it, the request is a GET. */
  body?: unknown;
  /** Whether the service answers this only to a page that is signed in. */
  signedIn: boolean;
  signal?: AbortSignal;
}

/** Ask the service one thing and check its result against `result`. */
export async function ask<T>({ path, result, body, signedIn, signal }: Ask<T>): Promise<T> {
  const key = signedIn ? token() : null;
  if (signedIn && !key) throw signedOut();
  const headers: Record<string, string> = { accept: "application/json" };
  if (key) headers.authorization = `Bearer ${key}`;
  if (body !== undefined) headers["content-type"] = "application/json";

  let response: Response;
  try {
    response = await fetch(path, {
      method: body === undefined ? "GET" : "POST",
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal,
    });
  } catch (error) {
    if (signal?.aborted) throw error;
    throw noAnswer();
  }
  if (response.status === 401) {
    forgetToken(key);
    throw signedOut();
  }
  return read(response, result);
}

async function read<T>(response: Response, result: z.ZodType<T>): Promise<T> {
  const answer: unknown = await response.json().catch(() => undefined);
  // The service always answers in JSON. An error without it comes from something that stands before it.
  if (answer === undefined && response.status >= 500) throw noAnswer();
  const spoken = z.object({ schema: z.number() }).safeParse(answer);
  if (spoken.success && spoken.data.schema > SCHEMA) {
    throw new ServiceError("newer-schema", "The anyrig service is newer than this page", "Reload the page");
  }
  if (spoken.success && spoken.data.schema < SCHEMA) {
    throw new ServiceError(
      "older-schema",
      "The anyrig service is older than this page",
      "Stop the service, start it again with anyrig serve, and open the link it prints",
    );
  }
  const refused = failure.safeParse(answer);
  if (refused.success) {
    const { cause, message, fix } = refused.data.error;
    throw new ServiceError(cause, message, fix);
  }
  const good = success.safeParse(answer);
  const checked = good.success ? result.safeParse(good.data.result) : undefined;
  if (!checked?.success) throw unreadable();
  return checked.data;
}
