// The menu: every section and page, and what a page that is not built yet will hold.
import { queryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { ask } from "./client";

const row = z.object({ name: z.string(), what: z.string(), starts: z.array(z.string()) });

const part = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("table"), title: z.string(), columns: z.array(z.string()) }),
  z.object({ kind: z.literal("settings"), title: z.string(), rows: z.array(row) }),
  z.object({ kind: z.literal("switches"), title: z.string(), columns: z.array(z.string()), rows: z.array(row) }),
  z.object({ kind: z.literal("points"), title: z.string(), points: z.array(z.string()) }),
]);

const state = z.discriminatedUnion("is", [
  z.object({ is: z.literal("ready") }),
  z.object({ is: z.literal("planned"), phase: z.number(), says: z.array(z.string()), parts: z.array(part) }),
]);

const page = z.object({ id: z.string(), title: z.string(), question: z.string(), state });

const section = z.object({ id: z.string(), title: z.string(), group: z.string(), pages: z.array(page).min(1) });

export const menu = z.object({
  sections: z.array(section).min(1),
  /** What each phase of the work is called, phase 1 first. */
  phases: z.array(z.string()),
});

export type Menu = z.infer<typeof menu>;
export type Section = z.infer<typeof section>;
export type Page = z.infer<typeof page>;
export type Plan = Extract<Page["state"], { is: "planned" }>;
export type Part = z.infer<typeof part>;
export type Row = z.infer<typeof row>;

/** It changes only with the program, so one answer lasts as long as the page is open. */
export const menuQuery = queryOptions({
  queryKey: ["menu"],
  queryFn: ({ signal }) => ask({ path: "/api/pages", result: menu, signedIn: false, signal }),
  staleTime: Number.POSITIVE_INFINITY,
});
