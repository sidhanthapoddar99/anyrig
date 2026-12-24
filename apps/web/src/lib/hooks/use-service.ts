// The one place that keeps the numbers fresh. Every other reader takes what is there.
import { type QueryClient, useQuery } from "@tanstack/react-query";
import { asServiceError, forgetToken, menuQuery, signIn, snapshotQuery, takeKey, TOKEN } from "@/lib/api";
import { type ServiceState, serviceState } from "@/lib/service-state";

const EVERY = 4000;
const SIGN_IN = ["sign-in"];

/** Signs in with the key when the page was opened by a link, also when the link is put into an open page. */
export function watchSignIn(client: QueryClient) {
  const enter = () => {
    const key = takeKey();
    if (!key) return;
    client
      .fetchQuery({ queryKey: SIGN_IN, queryFn: () => signIn(key).then(() => true), staleTime: 0 })
      .then(() => client.resetQueries(snapshotQuery))
      .catch(() => {
        // The signed-out screen reads the error from the query. With a good token the page just goes on.
      });
  };
  enter();
  addEventListener("hashchange", enter);
  addEventListener("storage", (event) => {
    if (event.key === TOKEN || event.key === null) void client.resetQueries(snapshotQuery);
  });
}

export function signOut(client: QueryClient) {
  forgetToken();
  client.removeQueries({ queryKey: SIGN_IN });
  void client.resetQueries(snapshotQuery);
}

/** Asks every few seconds while the page is visible, and says where the page stands. */
export function useService(): ServiceState {
  const numbers = useQuery({ ...snapshotQuery, refetchInterval: EVERY, refetchOnWindowFocus: "always" });
  const menu = useQuery({ ...menuQuery, refetchInterval: (query) => (query.state.data ? false : EVERY) });
  const entry = useQuery({ queryKey: SIGN_IN, queryFn: () => true, enabled: false });
  const error = numbers.error ?? (menu.data ? null : menu.error);
  return serviceState({
    hasNumbers: Boolean(numbers.data && menu.data),
    error: error && asServiceError(error),
    signingIn: entry.isFetching,
    signInError: entry.error && asServiceError(entry.error),
  });
}
