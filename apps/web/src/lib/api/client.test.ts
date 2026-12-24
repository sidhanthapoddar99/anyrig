import { afterEach, expect, test, vi } from "vitest";
import { getVersion } from "./index";

const answer = (body: string) => vi.stubGlobal("fetch", async () => new Response(body));

afterEach(() => vi.unstubAllGlobals());

test("gives the result of a good answer", async () => {
  answer('{"schema":1,"ok":true,"result":{"name":"anyrig","version":"0.1.0","schema_min":1,"schema_max":1}}');
  await expect(getVersion()).resolves.toMatchObject({ version: "0.1.0" });
});

test("passes on the cause and the fix of a refusal", async () => {
  answer('{"schema":1,"ok":false,"error":{"cause":"home","message":"Others can change it.","fix":"chmod 700"}}');
  await expect(getVersion()).rejects.toMatchObject({ cause: "home", message: "Others can change it.", fix: "chmod 700" });
});

test.each([
  ["a page instead of JSON", "<!doctype html>", "unreadable-answer"],
  ["a missing version", '{"schema":1,"ok":true,"result":{"name":"anyrig"}}', "unreadable-answer"],
  ["a newer schema", '{"schema":2,"ok":true,"result":{}}', "newer-schema"],
])("names the cause for %s", async (_what, body, cause) => {
  answer(body);
  await expect(getVersion()).rejects.toMatchObject({ cause });
});

test("says when nothing answers", async () => {
  vi.stubGlobal("fetch", async () => Promise.reject(new TypeError("Failed to fetch")));
  await expect(getVersion()).rejects.toMatchObject({ cause: "no-answer" });
});
