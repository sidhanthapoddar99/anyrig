import { createFileRoute } from "@tanstack/react-router";
import { JobPage } from "@/modules/job";

export const Route = createFileRoute("/_app/job/$key")({
  component: () => <JobPage jobKey={Route.useParams().key} />,
});
