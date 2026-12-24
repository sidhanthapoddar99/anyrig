import { createFileRoute } from "@tanstack/react-router";
import { RunPage } from "@/modules/run";

export const Route = createFileRoute("/_app/run/$id")({
  component: () => <RunPage id={Route.useParams().id} />,
});
