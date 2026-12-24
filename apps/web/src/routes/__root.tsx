// The outermost shell, rendered around every route. A route file stays thin: it picks a layout and
// mounts one module. It never calls the service itself.
import { createRootRoute, Outlet } from "@tanstack/react-router";

export const Route = createRootRoute({ component: Outlet });
