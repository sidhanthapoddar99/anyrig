// Keeps the numbers as fresh as the service has them, for as long as somebody looks at the page.
import type { QueryClient } from "@tanstack/react-query";
import { asServiceError, jobsQuery, type Live, listen, otherVersion, snapshotQuery } from "./api";
import { setConnection } from "./stores/connection";

/** Between two tries. The service is on this computer, so asking costs nothing. */
const AGAIN = 1000;
/** After an answer that simply ended. An update stops the service and starts it again at once. */
const AT_ONCE = 100;

const pause = (time: number) => new Promise((done) => setTimeout(done, time));

/** How much older than a saved setting a line can be that was on its way meanwhile. */
const ON_ITS_WAY = 10_000;

/** Whether these numbers were read before the ones that are here, which came with the answer to a change. */
export function isOvertaken(next: string, here: string | undefined): boolean {
  const older = here ? Date.parse(here) - Date.parse(next) : 0;
  // By more than that, the clock of the computer was set back, and the line is the truth.
  return older > 0 && older < ON_ITS_WAY;
}

export function take(client: QueryClient, { version, snapshot, jobs }: Live) {
  const here = client.getQueryData(snapshotQuery.queryKey)?.read_at;
  if (!isOvertaken(snapshot.read_at, here)) client.setQueryData(snapshotQuery.queryKey, snapshot);
  client.setQueryData(jobsQuery.queryKey, jobs);
  setConnection({ error: null, otherVersion: otherVersion(version) });
}

/** Listens until it is told to stop. A page that is not signed in has to be started again after the sign-in. */
export async function follow(client: QueryClient, signal: AbortSignal) {
  while (!signal.aborted) {
    let wait = AT_ONCE;
    try {
      await listen(signal, (now) => signal.aborted || take(client, now));
    } catch (error) {
      if (signal.aborted) return;
      const why = asServiceError(error);
      setConnection({ error: why });
      if (why.cause === "signed-out") return;
      wait = AGAIN;
    }
    await pause(wait);
  }
}

let turn: AbortController | undefined;

/** Listens from now on, with the token that is there now. */
export function followAgain(client: QueryClient) {
  turn?.abort();
  turn = undefined;
  if (document.hidden) return;
  turn = new AbortController();
  void follow(client, turn.signal);
}

/**
 * A page that nobody looks at lets go of its answer, because a browser keeps only a few open to one service
 * at a time, and the next page would wait for one forever.
 */
export function watchLive(client: QueryClient) {
  document.addEventListener("visibilitychange", () => followAgain(client));
  followAgain(client);
}
