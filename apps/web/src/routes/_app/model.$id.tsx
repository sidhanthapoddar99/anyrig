import { createFileRoute } from "@tanstack/react-router";
import { ModelPage } from "@/modules/model";

export const Route = createFileRoute("/_app/model/$id")({
  component: () => <ModelPage id={Route.useParams().id} />,
});
