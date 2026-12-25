import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import type { Chosen, Machine } from "@/lib/api";
import { Choice } from "./choice";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => <a href={to}>{children}</a>,
}));

const rented: Machine = {
  name: "b8 in birch",
  own_server: null,
  account: "birch",
  provider: "aws",
  region: "here",
  server_type: "b8",
  capacity: "on-demand",
};
const own: Machine = {
  name: "your own server desk",
  own_server: "desk",
  account: null,
  provider: null,
  region: null,
  server_type: null,
  capacity: null,
};
const chosen = (more: Partial<Chosen>): Chosen => ({
  machine: rented,
  expected: 1_200_000,
  most: 1_200_000,
  reason: "B8 in birch for $1.20, because it is the only one that fits.",
  why: "only-one",
  paid_by: null,
  command: "anyrig up --type b8 --account birch --region here --for 4h",
  next: null,
  left_out: { counts: {}, cheapest: [], accounts: [] },
  notes: [],
  time: "PT4H",
  ...more,
});

test("a rented machine goes into the form, and an own server has nothing to start", () => {
  const drawn = renderToStaticMarkup(<Choice chosen={chosen({})} />);
  expect(drawn).toContain("because it is the only one that fits.");
  expect(drawn).toContain('href="/servers/start"');
  const mine = renderToStaticMarkup(<Choice chosen={chosen({ machine: own, command: null })} />);
  expect(mine).toContain("your own server desk");
  expect(mine).not.toContain("/servers/start");
});

test("a cost that nobody can tell is no zero", () => {
  const drawn = renderToStaticMarkup(<Choice chosen={chosen({ expected: null })} />);
  expect(drawn).toContain("not known");
  expect(drawn).not.toContain("$0.00");
});
