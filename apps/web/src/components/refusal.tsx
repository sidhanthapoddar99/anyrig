import type { ServiceError } from "@/lib/api";

/** Why something was refused, and what helps. It is read out when it comes. */
export const Refusal = ({ why }: { why: Pick<ServiceError, "message" | "fix"> | null }) => (
  <div role="alert" className="wrap-anywhere">
    {why && (
      <>
        <p className="text-bad">{why.message}</p>
        <p className="text-fg-2">{why.fix}</p>
      </>
    )}
  </div>
);
