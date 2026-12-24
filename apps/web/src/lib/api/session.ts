// The token that proves to the service who is asking. It stands in localStorage and never in a cookie,
// because a browser sends a cookie of 127.0.0.1 to every port of the computer.

export const TOKEN = "anyrig.token";

export function token(): string | null {
  try {
    return localStorage.getItem(TOKEN);
  } catch {
    return null;
  }
}

export function keepToken(value: string) {
  localStorage.setItem(TOKEN, value);
}

/** Forgets the token, but only the one that was refused: another tab may have a newer one by now. */
export function forgetToken(refused: string | null = token()) {
  if (refused && token() === refused) localStorage.removeItem(TOKEN);
}

/**
 * Takes the key out of a link such as `http://127.0.0.1:8460/#key=…`, and out of the address and the
 * history at once, so nobody finds it there. Gives nothing when there is none.
 */
export function takeKey(): string | null {
  const found = /^#key=([^&]+)$/.exec(location.hash);
  if (!found?.[1]) return null;
  history.replaceState(history.state, "", location.pathname + location.search);
  try {
    return decodeURIComponent(found[1]);
  } catch {
    return found[1];
  }
}
