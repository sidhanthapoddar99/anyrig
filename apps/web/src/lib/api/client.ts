// The one place that calls the service. Every answer has the same envelope: a schema number, and either
// a result or an error with its cause, one sentence and the fix. It is checked here, so the rest of the
// app never sees a shape it does not know.
import { z } from "zod";
import { forgetToken, token } from "./session";
import { pageVersion } from "./version";

// zod would compile its checks into code while the page runs, and the service allows no such code.
z.config({ jitless: true });

/** The one envelope this page understands. */
const SCHEMA = 2;

const success = z.object({ schema: z.literal(SCHEMA), ok: z.literal(true), result: z.unknown() });

const refusal = z.object({ cause: z.string(), message: z.string(), fix: z.string() });
export type Refusal = z.infer<typeof refusal>;
export { refusal };

const failure = z.object({
  schema: z.literal(SCHEMA),
  ok: z.literal(false),
  error: refusal,
  /** The field of the form that has to change. */
  field: z.string().nullish(),
});

/**
 * A refusal by the service, or no readable answer from it. `cause` is stable; the texts are for people.
 * Beside the service's own causes there are `signed-out`, `no-answer`, `not-kept`,
 * `unreadable-answer`, `newer-schema` and `older-schema`.
 */
export class ServiceError extends Error {
  readonly cause: string;
  readonly fix: string;
  /** The field of the form that is the reason. Null when no field helps. */
  readonly field: string | null;

  constructor(cause: string, message: string, fix: string, field: string | null = null) {
    super(message);
    this.name = "ServiceError";
    this.cause = cause;
    this.fix = fix;
    this.field = field;
  }
}

/** Any error as something a person can read. */
export function asServiceError(error: unknown): ServiceError {
  if (error instanceof ServiceError) return error;
  return new ServiceError("internal", "Something went wrong on this page", "Reload the page");
}

export const signedOut = () =>
  new ServiceError("signed-out", "This page is not signed in", "Open the link that anyrig serve prints");

export const noAnswer = () => new ServiceError("no-answer", "The anyrig service does not answer", "Start it with: anyrig serve");

const unreadable = () =>
  new ServiceError(
    "unreadable-answer",
    "The anyrig service gave an answer this page cannot read",
    "If it stays after a reload, update anyrig",
  );

type Path = `/api/${string}`;

interface Request {
  path: Path;
  /** Sent as JSON with POST. Without it, the request is a GET. */
  body?: unknown;
  /** Whether the service answers this only to a page that is signed in. */
  signedIn: boolean;
  signal?: AbortSignal;
}

interface Ask<T> extends Request {
  result: z.ZodType<T>;
}

/** Asks the service one thing and checks its result against `result`. */
export async function ask<T>({ result, ...request }: Ask<T>): Promise<T> {
  return read(await send(request), result);
}

/** The bare answer, for one that goes on. Everything else goes through `ask`. */
export async function send({ path, body, signedIn, signal }: Request): Promise<Response> {
  const key = signedIn ? token() : null;
  if (signedIn && !key) throw signedOut();
  const headers: Record<string, string> = { accept: "application/json" };
  if (key) headers.authorization = `Bearer ${key}`;
  if (body !== undefined) {
    headers["content-type"] = "application/json";
    // The service refuses a page of another version, because it may mean something else by the same words.
    const version = pageVersion();
    if (version) headers["anyrig-page"] = version;
  }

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
  return response;
}

async function read<T>(response: Response, result: z.ZodType<T>): Promise<T> {
  const answer: unknown = await response.json().catch(() => undefined);
  // The service always answers in JSON. An error without it comes from something that stands before it.
  if (answer === undefined && response.status >= 500) throw noAnswer();
  return check(answer, result);
}

/** The result of an answer, or what the service refused. */
export function check<T>(answer: unknown, result: z.ZodType<T>): T {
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
    throw new ServiceError(cause, message, fix, refused.data.field ?? null);
  }
  const good = success.safeParse(answer);
  const checked = good.success ? result.safeParse(good.data.result) : undefined;
  if (!checked?.success) throw unreadable();
  return checked.data;
}
