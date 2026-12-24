import { createFileRoute } from "@tanstack/react-router";
import { MenuPage } from "../-menu-page";

export const Route = createFileRoute("/_app/$section/$page")({
  component: () => <MenuPage {...Route.useParams()} />,
});
