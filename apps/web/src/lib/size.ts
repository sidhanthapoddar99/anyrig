const UNITS = ["bytes", "kB", "MB", "GB", "TB"];

/** `48.2 MB`, with a space that never breaks. A thousand and not 1024, as the providers bill it. */
export function size(bytes: number): string {
  let [amount, unit] = [bytes, 0];
  while (amount >= 1000 && unit < UNITS.length - 1) [amount, unit] = [amount / 1000, unit + 1];
  return `${unit === 0 ? amount : amount.toFixed(1)}\u00a0${UNITS[unit]}`;
}
