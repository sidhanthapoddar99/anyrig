import { renderToStaticMarkup } from "react-dom/server";
import { createElement } from "react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Draft } from "./start-form";

const kept = new Map<string, string>();
beforeEach(() => {
  kept.clear();
  vi.stubGlobal("sessionStorage", {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => kept.set(key, value),
  });
});

/** The store as a page has it that was just loaded. */
async function load() {
  vi.resetModules();
  const store = await import("./start-form");
  const draft = () => {
    let now: Draft | undefined;
    renderToStaticMarkup(createElement(() => void (now = store.useDraft())));
    if (!now) throw new Error("nothing was drawn");
    return now;
  };
  return { ...store, draft };
}

test("the form and the key of its start outlive a reload, so a start that was not answered is no second one", async () => {
  const before = await load();
  before.changeForm({ server_type: "t3.small", name: "demo" });
  const draft = before.draft();
  expect(draft.key).not.toBe("");
  expect((await load()).draft()).toEqual(draft);
});

test("the next start has a key of its own, and no name that is taken", async () => {
  const store = await load();
  store.changeForm({ server_type: "t3.small", name: "demo", project: "weave", description: "a trial" });
  const { key } = store.draft();
  store.nextForm();
  const next = store.draft();
  expect(next.key).not.toBe(key);
  expect(next.form).toMatchObject({ server_type: "t3.small", project: "weave", name: "", description: "" });
});

test("what is kept and cannot be read is an empty form", async () => {
  for (const broken of ["{", "null", '{"key":"","form":{}}', '{"form":{"name":"x"}}']) {
    kept.set("anyrig.start", broken);
    expect((await load()).draft().form.name).toBe("");
  }
  kept.set("anyrig.start", '{"key":"k","form":{"name":"x","capacity":"free"}}');
  expect((await load()).draft()).toMatchObject({ key: "k", form: { name: "x", capacity: "on-demand", time: "" } });
});
