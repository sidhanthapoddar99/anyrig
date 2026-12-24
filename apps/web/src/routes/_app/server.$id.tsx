import { createFileRoute } from "@tanstack/react-router";
import { ServerPage } from "@/modules/server";

export const Route = createFileRoute("/_app/server/$id")({
  component: () => <ServerPage id={Route.useParams().id} />,
});
