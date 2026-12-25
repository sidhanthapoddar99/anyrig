// The entry. It signs in when a link brought a key, and mounts the router with the generated route tree.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createRouter, RouterProvider } from "@tanstack/react-router";
import { watchSignIn } from "./lib/hooks/use-service";
import { watchLive } from "./lib/live";
import { watchTheme } from "./lib/stores/theme";
import { routeTree } from "./routeTree.gen";
import "./styles/globals.css";

// The service is on this computer, so it can be asked without a network, and asking again at once is no use.
const client = new QueryClient({
  defaultOptions: { queries: { retry: false, networkMode: "always" }, mutations: { networkMode: "always" } },
});

// Before the router reads the address, so the key never gets into its history.
watchSignIn(client);
watchLive(client);
watchTheme();

const router = createRouter({ routeTree, scrollRestoration: true });

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no #root");
createRoot(root).render(
  <StrictMode>
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>
  </StrictMode>,
);
