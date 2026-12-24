// Where this page stands with the service, from the two questions it asked: for the numbers, and for the
// sign-in when it was opened by a link.
import type { ServiceError } from "./api";

export type ServiceState =
  | { is: "loading" }
  /** `why` says what was wrong with the link, when there was one. */
  | { is: "signed-out"; why: ServiceError | null }
  /** Nothing can be shown. */
  | { is: "stopped"; error: ServiceError }
  /** There are numbers. With `error` they are old, because the last question failed. */
  | { is: "here"; error: ServiceError | null };

export interface Answers {
  hasNumbers: boolean;
  error: ServiceError | null;
  signingIn: boolean;
  signInError: ServiceError | null;
}

export function serviceState({ hasNumbers, error, signingIn, signInError }: Answers): ServiceState {
  if (error?.cause === "signed-out") return signingIn ? { is: "loading" } : { is: "signed-out", why: signInError };
  // Another schema may mean other things by the same names, so the old numbers go too.
  if (error?.cause === "newer-schema" || error?.cause === "older-schema") return { is: "stopped", error };
  if (hasNumbers) return { is: "here", error };
  return error ? { is: "stopped", error } : { is: "loading" };
}
