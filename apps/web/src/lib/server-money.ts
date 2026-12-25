// What a server costs, as every page says it.
import type { Server } from "./api";
import { money, price } from "./money";

const NOT_KNOWN = "not known";

/** The price of an hour. Where the account pays in units, the dollars never stand there without them and their rate. */
export const hourOf = (server: Server) => (server.own_price ? server.price : price(server.price_per_hour));

/** What it has cost so far, in the same way. */
export function costOf(server: Server): string {
  if (server.cost_so_far === null) return NOT_KNOWN;
  return server.own_price ? (server.cost ?? NOT_KNOWN) : money(server.cost_so_far);
}
