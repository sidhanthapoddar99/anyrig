import { createFileRoute } from "@tanstack/react-router";
import { PageLayout } from "@/layout/page";
import { Home } from "@/modules/home";

export const Route = createFileRoute("/")({
  component: () => (
    <PageLayout>
      <Home />
    </PageLayout>
  ),
});
