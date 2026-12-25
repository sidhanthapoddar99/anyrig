// Amounts that can go either way. Rounded away from zero, so that no difference looks like none.
import type { Net } from "./api";
import { money } from "./money";

/** Such as `$12.31` or `-$0.05`. */
export const net = ({ amount, is_less }: Net) => (is_less && amount > 0 ? `-${money(amount)}` : money(amount));

/** The same for a difference, with a plus where the bill is higher. */
export const signed = (its: Net) => (its.is_less || its.amount === 0 ? net(its) : `+${net(its)}`);
