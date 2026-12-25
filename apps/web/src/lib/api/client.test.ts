import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { z } from "zod";
import { ask } from "./client";
import { TOKEN } from "./session";
import { signIn } from "./sign-in";

const result = z.object({ version: z.string() });
const question = { path: "/api/version", result, signedIn: false } as const;
const kept = new Map<string, string>();

function answer(body: string, status = 200) {
  const fetch = vi.fn(async (_path: string, _init: RequestInit) => new Response(body, { status }));
  vi.stubGlobal("fetch", fetch);
  return fetch;
}

beforeEach(() => {
  kept.clear();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => kept.set(key, value),
    removeItem: (key: string) => kept.delete(key),
  });
});
afterEach(() => vi.unstubAllGlobals());

const GOOD = '{"schema":2,"ok":true,"result":{"version":"0.1.0"}}';

test("gives the result of a good answer", async () => {
  answer(GOOD);
  await expect(ask(question)).resolves.toEqual({ version: "0.1.0" });
});

test("passes on the cause and the fix of a refusal", async () => {
  answer('{"schema":2,"ok":false,"error":{"cause":"home","message":"Others can change it","fix":"chmod 700"}}', 500);
  await expect(ask(question)).rejects.toMatchObject({ cause: "home", message: "Others can change it", fix: "chmod 700" });
});

test.each([
  ["a page instead of JSON", "<!doctype html>", 200, "unreadable-answer"],
  ["a missing version", '{"schema":2,"ok":true,"result":{}}', 200, "unreadable-answer"],
  ["a newer schema", '{"schema":3,"ok":true,"result":{}}', 200, "newer-schema"],
  ["a refusal in a newer schema", '{"schema":3,"ok":false,"error":{"why":"x"}}', 400, "newer-schema"],
  ["an older schema", '{"schema":1,"ok":true,"result":{}}', 200, "older-schema"],
  ["something before the service that finds it gone", "", 502, "no-answer"],
])("names the cause for %s", async (_what, body, status, cause) => {
  answer(body, status);
  await expect(ask(question)).rejects.toMatchObject({ cause });
});

test("says when nothing answers", async () => {
  vi.stubGlobal("fetch", async () => Promise.reject(new TypeError("Failed to fetch")));
  await expect(ask(question)).rejects.toMatchObject({ cause: "no-answer" });
});

test("sends the token only where it is needed, and asks nothing without one", async () => {
  const fetch = answer(GOOD);
  await expect(ask({ ...question, signedIn: true })).rejects.toMatchObject({ cause: "signed-out" });
  expect(fetch).not.toHaveBeenCalled();
  kept.set(TOKEN, "abc");
  await ask({ ...question, signedIn: true, body: { key: "caps.day", value: null } });
  expect(fetch.mock.lastCall?.[1]).toMatchObject({
    method: "POST",
    body: '{"key":"caps.day","value":null}',
    headers: { authorization: "Bearer abc" },
  });
  await ask(question);
  expect(fetch.mock.lastCall?.[1].headers).not.toHaveProperty("authorization");
});

test("a 401 signs out, and leaves a newer token of another tab alone", async () => {
  kept.set(TOKEN, "old");
  answer("{}", 401);
  await expect(ask({ ...question, signedIn: true })).rejects.toMatchObject({ cause: "signed-out" });
  expect(kept.has(TOKEN)).toBe(false);

  kept.set(TOKEN, "old");
  vi.stubGlobal("fetch", async () => {
    kept.set(TOKEN, "new");
    return new Response("{}", { status: 401 });
  });
  await expect(ask({ ...question, signedIn: true })).rejects.toMatchObject({ cause: "signed-out" });
  expect(kept.get(TOKEN)).toBe("new");
});

test("says so when the browser refuses to keep the sign-in", async () => {
  answer('{"schema":2,"ok":true,"result":{"token":"t0"}}');
  await signIn("key");
  expect(kept.get(TOKEN)).toBe("t0");
  vi.stubGlobal("localStorage", {
    setItem: () => {
      throw new DOMException("denied", "SecurityError");
    },
  });
  await expect(signIn("key")).rejects.toMatchObject({ cause: "not-kept", message: expect.stringContaining("used up") });
});

test("a change says which version the page came with, and a refusal names its field", async () => {
  const fetch = answer('{"schema":2,"ok":false,"field":"time","error":{"cause":"usage","message":"No","fix":"2h"}}', 400);
  vi.stubGlobal("document", { querySelector: () => ({ getAttribute: () => "0.1.0" }) });
  await expect(ask({ ...question, body: {} })).rejects.toMatchObject({ field: "time" });
  await expect(ask(question)).rejects.toMatchObject({ field: "time" });
  const [change, look] = fetch.mock.calls.map(([, { method, headers }]) => ({ method, headers }));
  expect(change).toMatchObject({ method: "POST", headers: { "anyrig-page": "0.1.0" } });
  expect(look?.method).toBe("GET");
});
