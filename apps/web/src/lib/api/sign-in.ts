import { z } from "zod";
import { ask, ServiceError } from "./client";
import { keepToken } from "./session";

const entered = z.object({ token: z.string().min(1) });

/** Trades the key from the link for the token and keeps it. The key works once. */
export async function signIn(key: string): Promise<void> {
  const { token } = await ask({ path: "/api/sign-in", body: { key }, result: entered, signedIn: false });
  try {
    keepToken(token);
  } catch {
    throw new ServiceError(
      "not-kept",
      "The browser refused to keep the sign-in, and the link is used up now",
      "Allow this page to store data in the browser's settings, or use another browser. Then open a new link.",
    );
  }
}
