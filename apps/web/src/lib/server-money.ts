// What a server costs, as every page says it.
import type { Server } from "./api";
import { money, price } from "./money";

const NOT_KNOWN = "not known";

/** The price of an hour. Where the account pays in units, the dollars never stand there without them and their rate. */
export function hourOf(server: Server): string {
  const isPlain = !server.own_price && server.taking?.now_per_hour == null;
  return isPlain ? price(server.price_per_hour) : server.price;
}

/** What it has cost so far, in the same way. */
export function costOf(server: Server): string {
  if (server.cost_so_far === null) return NOT_KNOWN;
  if (server.own_price) return server.cost ?? NOT_KNOWN;
  // Nobody tells anyrig when the price of a spot server moves.
  return money(server.cost_so_far) + (server.taking?.now_per_hour != null ? ", at the price of its start" : "");
}
