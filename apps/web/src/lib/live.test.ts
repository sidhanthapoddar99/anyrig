import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { jobsQuery, type Live, listen, ServiceError, snapshotQuery } from "./api";
import { follow, isOvertaken, take } from "./live";
import * as connection from "./stores/connection";

vi.mock("./api", async (load) => ({ ...(await load<typeof import("./api")>()), listen: vi.fn() }));

const now = (second: number) =>
  ({ version: "1", snapshot: { read_at: `2026-12-25T12:00:0${second}Z` }, jobs: [{ key: "one" }] }) as unknown as Live;

let said: (ServiceError | null | undefined)[] = [];
beforeEach(() => {
  vi.useFakeTimers();
  said = [];
  vi.spyOn(connection, "setConnection").mockImplementation(({ error }) => void said.push(error));
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const answers = (...all: ((onLine: (now: Live) => void) => Promise<void>)[]) =>
  vi.mocked(listen).mockReset().mockImplementation((signal, onLine) => {
    const next = all.shift();
    if (next) return next(onLine);
    return new Promise((_, no) => signal.addEventListener("abort", () => no(signal.reason)));
  });

test("a page that lost the service says so and comes back by itself", async () => {
  const lost = new ServiceError("no-answer", "", "");
  answers(
    async (onLine) => onLine(now(1)),
    () => Promise.reject(lost),
    () => Promise.reject(lost),
    async (onLine) => onLine(now(2)),
  );
  const client = new QueryClient();
  const stop = new AbortController();
  void follow(client, stop.signal);
  await vi.advanceTimersByTimeAsync(150);
  expect(said).toEqual([null, lost]);
  expect(client.getQueryData(snapshotQuery.queryKey)).toMatchObject({ read_at: now(1).snapshot.read_at });
  await vi.advanceTimersByTimeAsync(2000);
  expect(said).toEqual([null, lost, lost, null]);
  expect(client.getQueryData(snapshotQuery.queryKey)).toMatchObject({ read_at: now(2).snapshot.read_at });
  expect(client.getQueryData(jobsQuery.queryKey)).toEqual([{ key: "one" }]);
  stop.abort();
});

test("a page that is signed out stops asking", async () => {
  answers(() => Promise.reject(new ServiceError("signed-out", "", "")));
  await follow(new QueryClient(), new AbortController().signal);
  await vi.advanceTimersByTimeAsync(5000);
  expect(listen).toHaveBeenCalledTimes(1);
});

test("a line that was on its way does not undo a setting that was just saved", () => {
  const client = new QueryClient();
  client.setQueryData(snapshotQuery.queryKey, now(5).snapshot);
  take(client, now(4));
  expect(client.getQueryData(snapshotQuery.queryKey)).toEqual(now(5).snapshot);
  take(client, now(6));
  expect(client.getQueryData(snapshotQuery.queryKey)).toEqual(now(6).snapshot);
  // The clock of the computer was set back.
  expect(isOvertaken("2026-12-25T11:00:00Z", "2026-12-25T12:00:00Z")).toBe(false);
  expect(isOvertaken("2026-12-25T11:00:00Z", undefined)).toBe(false);
});
