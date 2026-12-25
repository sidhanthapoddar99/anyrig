// Whether the service answers, and which version it is. The numbers themselves are in the query cache.
import { useSyncExternalStore } from "react";
import type { ServiceError } from "@/lib/api";

export interface Connection {
  /** Why the numbers are old. Null while the service answers. */
  error: ServiceError | null;
  /** The version of the service, when this page came with another one. */
  otherVersion: string | null;
}

let now: Connection = { error: null, otherVersion: null };
const listeners = new Set<() => void>();

export function setConnection(next: Partial<Connection>) {
  const after = { ...now, ...next };
  if (after.error === now.error && after.otherVersion === now.otherVersion) return;
  now = after;
  for (const listener of listeners) listener();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export const useConnection = () => useSyncExternalStore(subscribe, () => now, () => now);
