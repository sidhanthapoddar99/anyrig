import { price } from "./money";

/** The value of a setting as text. Nothing means that none is set. */
export function valueText(value: unknown, isMoney: boolean): string {
  if (value === null || value === undefined || value === "") return "none";
  if (isMoney && typeof value === "number") return price(value);
  return typeof value === "string" ? value : JSON.stringify(value);
}
