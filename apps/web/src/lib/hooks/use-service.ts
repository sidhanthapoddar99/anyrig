// Who is signed in, and where the page stands with the service. The numbers come by themselves.
import { type QueryClient, useQuery } from "@tanstack/react-query";
import { asServiceError, forgetToken, jobsQuery, menuQuery, signIn, snapshotQuery, takeKey, TOKEN } from "@/lib/api";
import { followAgain } from "@/lib/live";
import { type ServiceState, serviceState } from "@/lib/service-state";
import { useConnection } from "@/lib/stores/connection";

/** Between two questions for the menu, until there is one. */
const EVERY = 4000;
const SIGN_IN = ["sign-in"];

/** Forgets what the last person saw, and listens with the token that is there now. */
function startOver(client: QueryClient) {
  void client.resetQueries(snapshotQuery);
  void client.resetQueries(jobsQuery);
  followAgain(client);
}

/** Signs in with the key when the page was opened by a link, also when the link is put into an open page. */
export function watchSignIn(client: QueryClient) {
  const enter = () => {
    const key = takeKey();
    if (!key) return;
    client
      .fetchQuery({ queryKey: SIGN_IN, queryFn: () => signIn(key).then(() => true), staleTime: 0 })
      .then(() => startOver(client))
      .catch(() => {
        // The signed-out screen reads the error from the query. With a good token the page just goes on.
      });
  };
  enter();
  addEventListener("hashchange", enter);
  addEventListener("storage", (event) => {
    if (event.key === TOKEN || event.key === null) startOver(client);
  });
}

export function signOut(client: QueryClient) {
  forgetToken();
  client.removeQueries({ queryKey: SIGN_IN });
  startOver(client);
}

/** Where the page stands. */
export function useService(): ServiceState {
  const numbers = useQuery(snapshotQuery);
  const menu = useQuery({ ...menuQuery, refetchInterval: (query) => (query.state.data ? false : EVERY) });
  const entry = useQuery({ queryKey: SIGN_IN, queryFn: () => true, enabled: false });
  const { error: lost } = useConnection();
  const error = lost ?? (menu.data ? null : menu.error);
  return serviceState({
    hasNumbers: Boolean(numbers.data && menu.data),
    error: error && asServiceError(error),
    signingIn: entry.isFetching,
    signInError: entry.error && asServiceError(entry.error),
  });
}
