// The menu that the program really gives, against the pages that are here.
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { Loading, SignedOut, Stopped } from "@/layout/gate/screens";
import { type Page, type Section, ServiceError } from "@/lib/api";
import { addressOf, findPage, phaseText, placeOf } from "@/lib/pages";
import { Planned } from "@/modules/planned";
import answer from "../../../anyrig/schemas/samples/pages.json";
import { READY } from "./-ready";

const menu = answer.result.sections as Section[];
const all = menu.flatMap((section) => section.pages.map((page): [string, Page] => [`${section.id}/${page.id}`, page]));

/** What a person reads of it, without the tags. */
const draw = (what: ReactNode) =>
  renderToStaticMarkup(what)
    .replace(/<[^>]+>/g, " ")
    .replaceAll("&#x27;", "'")
    .replaceAll("&amp;", "&");

test("every page that works has its component, and no component is left over", () => {
  const ready = all.filter(([, page]) => page.state.is === "ready").map(([address]) => address);
  expect(Object.keys(READY).toSorted()).toEqual(ready.toSorted());
});

const planned = all.flatMap(([address, page]) => (page.state.is === "planned" ? [{ address, page, plan: page.state }] : []));

test.each(planned)("draws the plan of $address", ({ page, plan }) => {
  const phase = phaseText(answer.result.phases, plan.phase);
  const drawn = <Planned page={page} plan={plan} phase={phase} />;
  const html = renderToStaticMarkup(drawn);
  const text = draw(drawn);
  expect(phase).toContain("·");
  for (const said of [page.title, page.question, phase, ...plan.says]) expect(text).toContain(said);
  for (const part of plan.parts) {
    expect(text).toContain(part.title);
    const inside = part.kind === "points" ? part.points : part.kind === "table" ? part.columns : part.rows.flatMap((row) => [row.name, row.what]);
    for (const said of inside) expect(text).toContain(said);
  }
  // Nothing on it can be used.
  const controls = html.match(/<(button|input)\b[^>]*>/g) ?? [];
  expect(controls.filter((control) => !/\bdisabled\b/.test(control))).toEqual([]);
});

test("finds a page by its address, as the program does", () => {
  const at = (address: string) => placeOf(menu, address, (id) => id === "gone")?.page.id;
  expect(at("/")).toBe("now");
  expect(at("/servers")).toBe("running");
  expect(at("/servers/past")).toBe("past");
  expect(at("/server/open")).toBe("running");
  expect(at("/server/gone")).toBe("past");
  expect(at("/run/any")).toBe("commands");
  expect(findPage(menu, "servers", "nothing")).toBeNull();
});

test("every address that is written in the source leads to a page", () => {
  const files = import.meta.glob<string>("../**/*.tsx", { query: "?raw", import: "default", eager: true });
  const known = new Set(menu.flatMap((section) => section.pages.map((page) => addressOf(section, page))));
  const written = Object.values(files).flatMap((text) =>
    [...text.matchAll(/\b(?:to|listed)="(\/[^"$]*)"/g)].map((one) => one[1] ?? ""),
  );
  expect(written.length).toBeGreaterThan(10);
  expect(written.filter((address) => !known.has(address))).toEqual([]);
});

test("each screen before the page says what to do", () => {
  expect(draw(<Loading />)).toContain("Loading");
  expect(draw(<SignedOut why={null} />)).toContain("anyrig serve");
  const used = new ServiceError("not-allowed", "This link was used already, or it is an old one", "");
  expect(draw(<SignedOut why={used} />)).toContain("This link was used already");
  expect(draw(<Stopped error={new ServiceError("no-answer", "", "")} />)).toContain("anyrig serve");
  const notKept = new ServiceError("not-kept", "The browser refused", "Allow this page to store data");
  expect(draw(<SignedOut why={notKept} />)).toContain("Allow this page to store data");
  const newer = draw(<Stopped error={new ServiceError("newer-schema", "It is newer", "Reload the page")} />);
  expect(newer.match(/Reload the page/g)).toHaveLength(1);
  expect(newer).toContain("This page is too old");
  expect(newer).toContain("It is newer");
});
