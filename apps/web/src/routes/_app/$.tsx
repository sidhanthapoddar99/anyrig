import { createFileRoute } from "@tanstack/react-router";
import { NotFound } from "@/modules/not-found";

export const Route = createFileRoute("/_app/$")({ component: NotFound });
