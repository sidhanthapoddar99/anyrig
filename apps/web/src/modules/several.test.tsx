// Servers that belong together, and what a server did while a command ran on it.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { type Group, type Page, type Run, type Sampled, type Server, type Snapshot, snapshotQuery } from "@/lib/api";
import { sampled } from "@/lib/api/samples";
import words from "../../../anyrig/schemas/samples/words.json";
import { Groups } from "./groups";
import { RunPage } from "./run";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => <a href={to}>{children}</a>,
}));

const page = { id: "groups", title: "Groups", question: "Question?" } as Page;
const at = "2026-12-25T16:00:00Z";
const server = (id: string, more: Partial<Server>) =>
  ({ id, name: `demo-${id}`, state: "proved", open: true, mine: true, reserved_end: at, proved_end: at, price_per_hour: 360_000, ...more }) as Server;
const group = (more: Partial<Group>): Group => ({
  name: "demo",
  servers: ["1", "2", "3"],
  open_servers: 2,
  asked: 4,
  price_per_hour: 720_000,
  cost_so_far: 1_000_000,
  most_it_can_cost: null,
  first_end: at,
  ...more,
});
const run = (more: Partial<Run>) =>
  ({ id: words.samples.run.run, server: "1", name: "make", command: ["make"], started_at: at, ended_at: at, exit_code: 0, is_sampled: true, ...more }) as Run;

function draw(what: ReactNode, snapshot: Partial<Snapshot>, samples?: Sampled): string {
  const client = new QueryClient();
  client.setQueryData(snapshotQuery.queryKey, { servers: [], own_servers: [], runs: [], groups: [], providers: [], ...snapshot } as Snapshot);
  if (samples) client.setQueryData(["samples", samples.run, true], samples);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{what}</QueryClientProvider>);
}
const plain = (html: string) => html.replace(/<[^>]+>/g, " ").replaceAll("\u00a0", " ").replace(/\s+/g, " ");

test("a group shows its servers together with those that are gone, and ends only what is open and ours", () => {
  const servers = [server("1", {}), server("2", { mine: false }), server("3", { open: false, state: "gone", gone_at: at }), server("9", {})];
  const text = plain(draw(<Groups page={page} />, { servers, groups: [group({})] }));
  for (const said of ["2 open, and 4 were asked for", "$1.00", "not known until their ends", "$0.72/h", "group: demo", "End 1 server ", "demo-3", "Gone"]) {
    expect(text).toContain(said);
  }
  expect(text).not.toContain("demo-9");
  // Nobody can end the servers of another computer here.
  const others = [server("1", { mine: false })];
  const theirs = plain(draw(<Groups page={page} />, { servers: others, groups: [group({ servers: ["1"], asked: null, open_servers: 1 })] }));
  expect(theirs).not.toMatch(/End \d/);
  expect(theirs).toContain("1 open The first ends");
  expect(plain(draw(<Groups page={page} />, {}))).toContain("No open servers belong together");
});

test("a run shows its samples as one chart for each number, and a gap as a gap", () => {
  const all = sampled.parse(words.samples.run);
  const shown = draw(<RunPage id={all.run} />, { runs: [run({})] }, all);
  const text = plain(shown);
  for (const chart of words.samples.charts) expect(text).toContain(`average ${chart.figures[0]}, highest ${chart.figures[1]}`);
  for (const said of [words.samples.rhythm, words.samples.unseen, `anyrig samples ${all.run} --csv`]) expect(text).toContain(said);
  expect(shown.match(/<figure/g)).toHaveLength(8);
  // The gap lies from the first second to the seventh, and the line ends before it and begins again behind it.
  expect(shown.match(/bg-unseen"[^>]*style="left:12.5%;width:75%"/g)).toHaveLength(8);
  expect(shown).toContain('d="M0 97H1"');
  expect(shown).toContain('d="M7 2.6H8"');

  // What the server does not have is no chart of nothing.
  const no = { gpu_percent: null, gpu_memory_bytes: null };
  const small = { ...all, gpus: null, summary: all.summary && { ...all.summary, ...no }, samples: all.samples.map((one) => ({ ...one, ...no })) };
  expect(draw(<RunPage id={all.run} />, { runs: [run({})] }, small).match(/<figure/g)).toHaveLength(6);
  const early = { ...all, summary: null, samples: [], gaps: [] };
  expect(draw(<RunPage id={all.run} />, { runs: [run({})] }, early)).toContain("The first sample is not here yet.");
  expect(draw(<RunPage id={all.run} />, { runs: [run({ is_sampled: false })] })).not.toContain("What its server did");
});
