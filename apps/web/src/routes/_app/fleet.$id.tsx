import { createFileRoute } from "@tanstack/react-router";
import { FleetPage } from "@/modules/fleet";

export const Route = createFileRoute("/_app/fleet/$id")({
  component: () => <FleetPage id={Route.useParams().id} />,
});
