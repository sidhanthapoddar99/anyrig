import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import type { Chosen, Machine } from "@/lib/api";
import { Choice, formOf } from "./choice";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => <a href={to}>{children}</a>,
}));

const rented: Machine = {
  name: "b8 in birch",
  account: "birch",
  provider: "aws",
  region: "here",
  server_type: "b8",
  capacity: "on-demand",
  host: null,
  after_end_per_hour: null,
};
const job = { time: "4h", traffic_out: "100G" };
const chosen = (more: Partial<Chosen>): Chosen => ({
  machine: rented,
  expected: 1_200_000,
  most: 1_200_000,
  reason: "B8 in birch for $1.20, because it is the only one that fits.",
  why: "only-one",
  paid_by: null,
  paid_already: null,
  falls_back: false,
  command: "anyrig up --type b8 --account birch --region here --for 4h",
  next: null,
  left_out: { counts: {}, cheapest: [], accounts: [] },
  own_servers: [],
  notes: [],
  time: "PT4H",
  ...more,
});

test("a machine goes into the form with the job that its price is for", () => {
  const drawn = renderToStaticMarkup(<Choice chosen={chosen({})} job={job} />);
  expect(drawn).toContain("because it is the only one that fits.");
  expect(drawn).toContain('href="/servers/start"');
  expect(drawn).not.toContain("Your own servers");
  expect(formOf(rented, job)).toEqual({ account: "birch", region: "here", server_type: "b8", capacity: "on-demand", ...job });
  expect(formOf({ ...rented, capacity: "spot" }, job, "any")).toMatchObject({ capacity: "any" });
});

test("an own server stands beside the choice, and an account that is left out says how to allow it", () => {
  const own_servers = [{ name: "desk", price_per_hour: null, price: "no price" }];
  const accounts = [{ account: "vast", why: "strangers", says: "its machines belong to strangers", fix: "Name it: --account vast" }];
  const more = { own_servers, left_out: { counts: {}, cheapest: [], accounts } };
  const drawn = renderToStaticMarkup(<Choice chosen={chosen(more)} job={job} />);
  for (const words of ["desk", "no price", "not in the choice", "belong to strangers. Name it: --account vast"]) {
    expect(drawn).toContain(words);
  }
});

test("a cost that nobody can tell is no zero", () => {
  const drawn = renderToStaticMarkup(<Choice chosen={chosen({ expected: null })} job={job} />);
  expect(drawn).toContain("not known");
  expect(drawn).not.toContain("$0.00");
});
