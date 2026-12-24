import { createFileRoute } from "@tanstack/react-router";
import { MenuPage } from "../-menu-page";

export const Route = createFileRoute("/_app/$section/")({
  component: () => <MenuPage section={Route.useParams().section} />,
});
