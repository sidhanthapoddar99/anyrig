import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import type { Server } from "@/lib/api";
import { serverSays } from "@/lib/server-state";
import { Ends } from "./ends";

const HOUR = 3_600_000;
const at = (hours: number) => new Date(Date.now() + hours * HOUR + 30_000).toISOString();
const draw = (proved_end: string | null, reserved_end: string) =>
  renderToStaticMarkup(<Ends server={{ proved_end, reserved_end } as Server} />)
    .replace(/<[^>]+>/g, " ")
    .replaceAll("\u00a0", " ");

test("a proved end says how far away it is", () => {
  const text = draw(at(3), at(4));
  expect(text).toContain("in 3 h");
  expect(text).not.toContain("planned");
});

test("an end that is not proved never reads as certain", () => {
  const text = draw(null, at(3));
  expect(text).toContain("not proved");
  expect(text).toMatch(/planned\s+(today|tomorrow) \d\d:\d\d/);
  expect(text).not.toMatch(/\bin \d/);
});

test("past a planned end, no text says that the server had to end", () => {
  const server = { state: "pending", proved_end: null, reserved_end: at(-2) } as Server;
  const { label, means } = serverSays(server, Date.now());
  expect(label).toBe("Past its end");
  expect(means).toContain("Its planned end was");
  expect(means).not.toContain("had to end");
});
