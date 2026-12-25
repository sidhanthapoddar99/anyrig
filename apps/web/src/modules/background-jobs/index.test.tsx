// What the page of the background jobs says. A command and its output are a person's own words, and any program can put
// what it likes in there.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import type { BackgroundJob, JobShown } from "@/lib/api";
import { isOver, jobTone } from "@/lib/background-state";
import { BackgroundJobs } from ".";
import { OneJob } from "./components/one-job";

const page = { id: "background", title: "Background jobs", question: "What goes on alone?", state: { is: "ready" as const } };
const NOW = "2026-12-24T10:30:00Z";
const HOSTILE = "<img src=x onerror=alert(1)>";

const line = (more: Partial<BackgroundJob>): BackgroundJob => ({
  id: "rec_01kdvdna00000000000000abcd",
  name: "train",
  project: null,
  state: "running",
  state_words: "running",
  server: "rec_01kdvdna00000000000000wxyz",
  server_name: "train-1",
  servers: 1,
  started_at: NOW,
  ended_at: null,
  seconds: 60,
  exit_code: null,
  last_line: "epoch 1",
  is_whole: false,
  seen_at: NOW,
  is_old: false,
  is_open: true,
  is_ours: true,
  problem: null,
  ...more,
});

const shown = (its: BackgroundJob, more: Partial<JobShown["job"]> = {}): JobShown => ({
  line: its,
  job: {
    command: ["sh", "-c", HOSTILE],
    runs_in: null,
    out: { here: 10, there: 20 },
    err: { here: 0, there: 0 },
    no_room: null,
    pulls: [],
    ends_server: true,
    saves_until: null,
    problem: null,
    ...more,
  },
  saves: [],
  lost: [],
  cost_so_far: null,
  server_ends_at: null,
});

function draw(what: ReactNode, known: [unknown[], unknown][]): string {
  const client = new QueryClient();
  for (const [key, said] of known) client.setQueryData(key, said);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{what}</QueryClientProvider>);
}

const about = (its: BackgroundJob, said: JobShown) =>
  draw(<OneJob line={its} onChange={() => {}} />, [[["background", its.id, its.seen_at, its.state], said]]);

test("a job without a known code is never shown as a good one", () => {
  const ended = line({ state: "ended", state_words: "ended", ended_at: NOW });
  expect(jobTone(ended)).toBe("warn");
  expect(jobTone({ ...ended, exit_code: 0 })).toBe("good");
  expect(jobTone({ ...ended, exit_code: 3 })).toBe("bad");
  expect(jobTone({ ...ended, exit_code: 0, is_old: true })).toBe("warn");
  expect(about(ended, shown(ended))).toMatch(/Exit code.*not known/);
});

test("a job that ran out of servers is over, and one that waits for the next is not", () => {
  expect(isOver(line({ state: "no-server" }))).toBe(true);
  expect(isOver(line({ state: "waiting" }))).toBe(false);
  const over = line({ state: "no-server", state_words: "without a server" });
  expect(about(over, shown(over))).not.toContain("Stop this job");
  expect(about(line({}), shown(line({})))).toContain("Stop this job");
  // Only the computer that started it may stop it.
  const theirs = line({ is_ours: false });
  expect(about(theirs, shown(theirs))).not.toContain("Stop this job");
});

test("nothing that a command says becomes a part of the page", () => {
  const its = line({ last_line: HOSTILE, name: HOSTILE });
  const list = draw(<BackgroundJobs page={page} />, [
    [["look", "background"], { asked_at: NOW, jobs: [its], damaged: [] }],
  ]);
  expect(list).toContain("&lt;img src=x");
  expect(list).not.toContain("<img");
  expect(about(its, shown(its))).not.toContain("<img");
});

test("a server that the job lost says why it is gone", () => {
  const its = line({});
  const lost = [{ id: "rec_1", name: "first", ended_how: "taken-back" as const }];
  const says = about(its, { ...shown(its), lost }).replaceAll("<!-- -->", "");
  expect(says).toContain("first, ended: Taken back by its provider");
});

test("the last whole save is named with the command that brings it here", () => {
  const its = line({});
  const save = { number: 2, place: "a", made_at: NOW, bytes: 10 };
  const whole = { ...shown(its), saves: [{ ...save, state: "whole" }] };
  expect(about(its, whole)).toContain(`anyrig jobs fetch ${its.id}`);
  const half = { ...shown(its), saves: [{ ...save, state: "not-whole" }] };
  expect(about(its, half)).not.toContain("anyrig jobs fetch");
});
