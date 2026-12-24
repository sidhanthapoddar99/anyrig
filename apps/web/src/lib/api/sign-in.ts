import { z } from "zod";
import { ask } from "./client";
import { keepToken } from "./session";

const entered = z.object({ token: z.string().min(1) });

/** Trades the key from the link for the token and keeps it. The key works once. */
export async function signIn(key: string): Promise<void> {
  const { token } = await ask({ path: "/api/sign-in", body: { key }, result: entered, signedIn: false });
  keepToken(token);
}
