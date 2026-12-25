import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { type Live, listen, SILENCE } from "./live";
import { TOKEN } from "./session";
import { otherVersion } from "./version";

const snapshot = {
  read_at: "2026-12-25T12:00:00Z",
  computer: { id: "node", name: "desk", system: "Linux", processor: "x", version: "0.1.0", home: "/home" },
  servers: [],
  open_servers: 0,
  runs: [],
  groups: [],
  waiting: [],
  copies: [],
  kept: [],
  spending: {
    zone: "UTC",
    today: 0,
    month: 0,
    per_hour: 0,
    still_reserved: 0, kept_month: 0, kept_per_month: 0, kept_at_least: false,
    days: [],
    by_account: [],
    by_project: [],
    at_least: false,
    open_at_least: false,
  },
  limits: [],
  providers: [],
  accounts: [],
  own_servers: [],
  settings: { file: "/config.toml", fields: [], in_force: [] },
  problems: [],
  service: { runs: true, says: "It runs", log: "/home/me/.anyrig/service/log", work: [] },
  notices: [],
  units: [],
};
const line = (version: string) => `${JSON.stringify({ schema: 2, ok: true, result: { version, snapshot, jobs: [] } })}\n`;
const REFUSED = '{"schema":2,"ok":false,"error":{"cause":"home","message":"Others can change it","fix":"chmod 700"}}\n';

/** An answer that goes on until the test ends it, or until the page lets go of it. */
function service(status = 200) {
  let to: ReadableStreamDefaultController<Uint8Array> | undefined;
  const fetch = vi.fn(async (_path: string, init: RequestInit) => {
    const body = new ReadableStream<Uint8Array>({ start: (controller) => void (to = controller) });
    init.signal?.addEventListener("abort", () => to?.error(init.signal?.reason));
    return new Response(body, { status });
  });
  vi.stubGlobal("fetch", fetch);
  const encoder = new TextEncoder();
  return { fetch, say: (text: string) => to?.enqueue(encoder.encode(text)), end: () => to?.close() };
}

/** Lets everything that is ready happen. */
const settle = () => vi.advanceTimersByTimeAsync(1);

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("localStorage", { getItem: (key: string) => (key === TOKEN ? "token" : null), removeItem: () => undefined });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

test("hands over each line once it is whole, and ends when the service ends", async () => {
  const { fetch, say, end } = service();
  const heard: Live[] = [];
  const done = listen(new AbortController().signal, (now) => heard.push(now));
  await settle();
  expect(fetch.mock.calls[0]?.[1].headers).toMatchObject({ authorization: "Bearer token" });
  say(line("1").slice(0, 40));
  await settle();
  expect(heard).toEqual([]);
  say(line("1").slice(40) + line("2"));
  await settle();
  expect(heard.map((now) => now.version)).toEqual(["1", "2"]);
  end();
  await expect(done).resolves.toBeUndefined();
});

test("a service that is silent for too long does not answer", async () => {
  const { say } = service();
  const heard: Live[] = [];
  const done = listen(new AbortController().signal, (now) => heard.push(now)).catch((error) => error);
  await settle();
  // It is there as long as it says something.
  for (let at = 0; at < 3; at++) {
    say(line("1"));
    await vi.advanceTimersByTimeAsync(SILENCE - 1000);
  }
  expect(heard).toHaveLength(3);
  await vi.advanceTimersByTimeAsync(1000);
  expect(await done).toMatchObject({ cause: "no-answer" });
});

test("a refusal in a line and an answer that is none are both told", async () => {
  const one = service();
  const refused = listen(new AbortController().signal, () => undefined).catch((error) => error);
  await settle();
  one.say(REFUSED);
  expect(await refused).toMatchObject({ cause: "home", fix: "chmod 700" });

  vi.stubGlobal("fetch", async () => new Response("not found", { status: 404 }));
  await expect(listen(new AbortController().signal, () => undefined)).rejects.toMatchObject({ cause: "unreadable-answer" });
  vi.stubGlobal("fetch", async () => new Response("", { status: 401 }));
  await expect(listen(new AbortController().signal, () => undefined)).rejects.toMatchObject({ cause: "signed-out" });
});

test("a page knows when the service is another version than it came with", () => {
  // The page of the development server belongs to the first service that answers it.
  expect(otherVersion("0.1.0")).toBeNull();
  expect(otherVersion("0.1.0")).toBeNull();
  expect(otherVersion("0.2.0")).toBe("0.2.0");
});
