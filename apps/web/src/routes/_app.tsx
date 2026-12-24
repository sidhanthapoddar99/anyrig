// Every page stands behind the gate and inside the frame. The search part of an address holds the filters
// of a list, all of them texts.
import { createFileRoute, Outlet } from "@tanstack/react-router";
import { z } from "zod";
import { AppLayout } from "@/layout/app";
import { Gate } from "@/layout/gate";

export const Route = createFileRoute("/_app")({
  validateSearch: z.record(z.string(), z.coerce.string().optional().catch(undefined)),
  component: () => (
    <Gate>
      {(error) => (
        <AppLayout error={error}>
          <Outlet />
        </AppLayout>
      )}
    </Gate>
  ),
});
