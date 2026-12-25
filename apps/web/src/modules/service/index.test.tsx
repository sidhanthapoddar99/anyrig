// The page says whether the service runs, and a page with open servers says when nobody watches them.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { NotWatched } from "@/components/not-watched";
import { type Page, type Snapshot, snapshotQuery } from "@/lib/api";
import { noAnswer } from "@/lib/api/client";
import { setConnection } from "@/lib/stores/connection";
import { Service } from ".";

vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <a>{children}</a> }));

const page = { id: "service", title: "Service", question: "Does it run?" } as Page;
const minutes = (from: number) => new Date(Date.now() + from * 60_000 + 1000).toISOString();

function draw(what: ReactNode, service: Partial<Snapshot["service"]>): string {
  const client = new QueryClient();
  const all = { note: null, process: null, version: null, started_at: null, ended_at: null, page: null, log: "/log", work: [] };
  client.setQueryData(snapshotQuery.queryKey, { service: { ...all, ...service } } as unknown as Snapshot);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{what}</QueryClientProvider>)
    .replace(/<[^>]+>/g, " ")
    .replaceAll("\u00a0", " ")
    .replace(/\s+/g, " ");
}

test("a service that runs shows its work, and how to stop it", () => {
  const work = [
    { title: "Watch", last: minutes(-3), next: minutes(2), says: "All stand as recorded", is_well: true },
    { title: "Prices", last: null, next: minutes(-1), says: "Not yet", is_well: true },
  ];
  const said = draw(<Service page={page} />, { runs: true, says: "It runs", process: 42, work });
  for (const part of ["It runs", "42", "/log", "All stand as recorded", "not yet", "now", "anyrig service stop"]) {
    expect(said).toContain(part);
  }
  expect(draw(<NotWatched />, { runs: true, says: "It runs" })).toBe("");
});

test("a service that does not run says why, and never that a server would go on", () => {
  const note = "Servers are open, and the background service does not run";
  const said = draw(<Service page={page} />, { runs: false, says: "It was stopped", note, process: 42 });
  for (const part of ["It was stopped", note, "anyrig service start"]) expect(said).toContain(part);
  expect(said).not.toContain("42");
  const idle = draw(<Service page={page} />, { runs: false, says: "It has not run here yet" });
  expect(idle).toContain("Every server ends by itself");
  expect(draw(<NotWatched />, { runs: false, says: "", note })).toContain(note);
});

test("a page that nobody answers any more does not say that the service runs", () => {
  setConnection({ error: noAnswer() });
  const said = draw(<Service page={page} />, { runs: true, says: "It runs" });
  setConnection({ error: null });
  expect(said).toContain("Whether it runs is not known now");
  expect(said).not.toContain("It runs");
});
