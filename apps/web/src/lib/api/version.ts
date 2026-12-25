// Which anyrig this page came with. An open page outlives an update, and then it is older than the service.

let came: string | null = null;

/** The version in the page's own head. The service writes it there. */
export function pageVersion(): string | null {
  came ??= globalThis.document?.querySelector('meta[name="anyrig-version"]')?.getAttribute("content") ?? null;
  return came;
}

/**
 * The version that the service runs now, when it is another one than this page's. The page of the development
 * server has no version in its head, so it belongs to the first service that answers it.
 */
export function otherVersion(running: string): string | null {
  came = pageVersion() ?? running;
  return came === running ? null : running;
}
