/** Round marks for an axis from zero: three or four of them, the last at or above the largest value. */
export function marks(largest: number): number[] {
  if (largest <= 0) return [0];
  const rough = largest / 3;
  const ten = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((times) => times * ten).find((size) => size >= rough) ?? 10 * ten;
  const steps = Math.ceil(largest / step);
  return Array.from({ length: steps + 1 }, (_, place) => Math.round(place * step));
}
