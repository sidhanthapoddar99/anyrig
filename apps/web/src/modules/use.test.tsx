// What the pages about use say of a server. The words are the service's own, and nothing that nobody saw is a zero.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import type { Server, ServersUse, ServerUse } from "@/lib/api";
import { Notice } from "@/components/callout";
import { UseOfServer } from "./server/components/use";
import { Use } from "./use";

vi.mock("@tanstack/react-router", async (all) => ({
  ...(await all<object>()),
  Link: ({ children, to }: { children: ReactNode; to: string }) => <a href={to}>{children}</a>,
}));

const page = { id: "use", title: "Use", question: "Which servers do nothing?", state: { is: "ready" as const } };
const NOW = "2026-12-24T10:30:00Z";

const one = (server: string, more: object): ServerUse =>
  ({
    server,
    name: `name-${server}`,
    is_own: false,
    price: "$1.00/h",
    open: true,
    stands: { is: "not-known", word: "? not known", idle_since: null, why: "nobody looked at it yet", fix: null },
    looked_at: null,
    silent_since: null,
    silent_why: null,
    words: { cpu: "not known", memory: "not known", disk: "not known", gpu: "not known", network: "not known", looked: "never" },
    idle_cost_words: null,
    idle_in_all: null,
    hours: [],
    not_known: [],
    ...more,
  }) as ServerUse;

const idle = { is: "idle", word: "○ idle for 2h 05m", idle_since: NOW, why: null, fix: "anyrig down it" };

function draw(what: ReactNode, key: string, servers: ServerUse[], idle_price: string | null = null): string {
  const client = new QueryClient();
  const said: ServersUse = { read_at: NOW, watch: true, idle_minutes: 60, servers, idle_price, hint: null };
  client.setQueryData(["look", "usage", key], said);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{what}</QueryClientProvider>).replaceAll("\u00a0", " ");
}

test("an own server that does nothing costs nobody anything", () => {
  const own = one("b", { is_own: true, price: "free", stands: { ...idle, fix: null } });
  const alone = draw(<Use page={page} />, "all", [own]);
  expect(alone).toContain("idle for 2h 05m");
  expect(alone).not.toContain("nothing. Together");
  expect(alone).toContain('href="/accounts/own-servers"');
  const both = draw(<Use page={page} />, "all", [one("a", { stands: idle }), own], "1.94 ACT an hour, no dollar value known");
  expect(both).toContain("1 server does nothing. Together: 1.94 ACT an hour, no dollar value known.");
});

test("what nobody saw is never a zero", () => {
  const server = { id: "a", open: true, mine: true, has_ssh: true } as Server;
  const words = { cpu: "12%", memory: "not known", gpu: "not known" };
  const hour = { hour: "2026-12-24T09:00:00Z", seconds_seen: 600, idle_seconds: 0, memory_percent: null, gpu_percent: null, cpu_percent: 12.5, words };
  const shown = draw(<UseOfServer server={server} />, "a", [one("a", { hours: [hour] })]);
  expect(shown).toContain("nobody looked at it yet");
  // The service rounds, and the page repeats it. An hour that nobody saw says so.
  expect(shown).toContain(": 12%");
  expect(shown).not.toMatch(/: 0%|13%/);
  expect(shown.match(/aria-label="[^"]*: not known"/g)).toHaveLength(23);
  // No bars for what no hour has.
  expect(shown.match(/<figure/g)).toHaveLength(1);
});

test("a notice leads to its server, or else to its page", () => {
  const notice = { id: "n", message: "Something waits", fix: "Do it", account: null, server: null, page: null, since: null };
  const shown = (more: object) => draw(<Notice notice={{ ...notice, ...more }} />, "all", []);
  expect(shown({ server: "rec_1" })).toContain('href="/server/rec_1"');
  expect(shown({ page: "spending/credits" })).toContain('href="/spending/credits"');
  expect(shown({})).not.toContain("href");
});
