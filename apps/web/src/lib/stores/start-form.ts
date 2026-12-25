// What stands in the form of a new server. It outlives a reload, together with the key of the start, so a
// start that was sent and never answered can be sent again without a second server.
import { useSyncExternalStore } from "react";
import { z } from "zod";
import { newKey } from "@/lib/api";
import { CAPACITIES, EMPTY, type StartForm } from "@/lib/start-fields";

/** For this tab alone, as long as it is open. A copy of the tab takes it along, key and all. */
const KEPT = "anyrig.start";

export interface Draft {
  key: string;
  form: StartForm;
}

const text = z.string().catch("");
const draft = z.object({
  key: z.string().min(1),
  form: z.object({
    account: text,
    server_type: text,
    region: text,
    capacity: z.enum(Object.keys(CAPACITIES) as (keyof typeof CAPACITIES)[]).catch("on-demand"),
    count: text,
    at_least: text,
    time: text,
    traffic_out: text,
    name: text,
    project: text,
    labels: text,
    description: text,
    max_usd: text,
  }),
});

const listeners = new Set<() => void>();
let now: Draft | null = null;

function read(): Draft {
  try {
    const kept = draft.safeParse(JSON.parse(sessionStorage.getItem(KEPT) ?? "null"));
    if (kept.success) return kept.data;
  } catch {
    // Nothing is kept, or nothing can be. The form is then an empty one.
  }
  return { key: newKey(), form: EMPTY };
}

const get = () => (now ??= read());

function set(next: Draft) {
  now = next;
  try {
    sessionStorage.setItem(KEPT, JSON.stringify(next));
  } catch {
    // It goes on without being kept.
  }
  for (const listener of listeners) listener();
}

export const changeForm = (change: Partial<StartForm>) => set({ ...get(), form: { ...get().form, ...change } });

/** After a start was taken on: the next one is another start. What was only for this one server goes. */
export const nextForm = () => set({ key: newKey(), form: { ...get().form, name: "", description: "" } });

/** After a key was refused because it stands for another start already. */
export const freshKey = () => set({ ...get(), key: newKey() });

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export const useDraft = () => useSyncExternalStore(subscribe, get, get);
