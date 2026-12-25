// The places of the numbers of a quote. They stand there before the numbers are known, each as large as the
// number that will come, so nothing on the page moves then.
import type { Limit } from "./api";
import { price } from "./money";

export interface Place {
  name: string;
  /** A text of the usual length. */
  like: string;
}

const PRICE: Place = { name: "Price", like: "$0.0000/h" };
const END = "Wed 30 Sep 2026, 00:00, in 23h 59m";
const MOST: Place = { name: "Most it can cost", like: "$00.00" };

export const START: Place[] = [PRICE, { name: "Ends by itself", like: END }, MOST];

export const EXTENSION: Place[] = [
  { name: "Ends by itself", like: END },
  { name: "New end", like: END },
  PRICE,
  { name: "It adds", like: "$00.00" },
  MOST,
];

const SPAN = { day: "last 24 hours", month: "this month" } as const;

/** What a cap covers, such as "last 24 hours, all accounts". */
export const covers = (account: string | null, span: Limit["span"]) =>
  `${SPAN[span]}, ${account === null ? "all accounts" : `account ${account}`}`;

/** One place for each cap that covers this account. The first of them has the name. */
export const capPlaces = (limits: Limit[], account: string | null): Place[] =>
  limits
    .flatMap((limit) =>
      limit.cap !== null && (limit.account === null || limit.account === account)
        ? [`${price(limit.cap)} of ${price(limit.cap)}, ${covers(limit.account, limit.span)}`]
        : [],
    )
    .map((like, at) => ({ name: at === 0 ? "Left after it" : "", like }));
