import type { Server } from "@/lib/api";
import { endOf } from "@/lib/server-state";
import { Distance, Moment } from "./moment";

/** When an open server ends. An end that is not proved is only planned, and says so. */
export function Ends({ server }: { server: Server }) {
  const { at, proved } = endOf(server);
  return (
    <>
      {proved ? <Distance at={at} /> : "not proved"}
      <span className="block text-xs text-fg-2">
        {!proved && "planned "}
        <Moment at={at} />
      </span>
    </>
  );
}
