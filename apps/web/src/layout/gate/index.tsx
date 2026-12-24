import type { ReactNode } from "react";
import { asServiceError, type ServiceError } from "@/lib/api";
import { useService } from "@/lib/hooks/use-service";
import { Loading, SignedOut, Stopped } from "./screens";

interface Props {
  /** Draws the page once there are numbers. The error says why they are old. */
  children: (error: ServiceError | null) => ReactNode;
}

/** Stands before every page: nothing shows until somebody is signed in and the service has answered. */
export function Gate({ children }: Props) {
  const service = useService();
  switch (service.is) {
    case "loading":
      return <Loading />;
    case "signed-out":
      return <SignedOut why={service.why} />;
    case "stopped":
      return <Stopped error={service.error} />;
    case "here":
      return children(service.error);
  }
}

/** What stands in place of a page that broke. */
export const Broken = ({ error }: { error: unknown }) => <Stopped error={asServiceError(error)} />;
