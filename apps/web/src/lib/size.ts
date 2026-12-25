const UNITS = ["B", "kB", "MB", "GB", "TB"];

/**
 * `48.2 MB`, with a space that never breaks. A thousand and not 1024, as the providers bill it, and rounded down,
 * as the program writes it.
 */
export function size(bytes: number): string {
  let [one, unit] = [1, 0];
  while (bytes >= one * 1000 && unit < UNITS.length - 1) [one, unit] = [one * 1000, unit + 1];
  return `${unit === 0 ? bytes : (Math.floor(bytes / (one / 10)) / 10).toFixed(1)}\u00a0${UNITS[unit]}`;
}
