// Numbers over time as a line, each drawn over the whole time that it stands for. Nothing is drawn between two
// numbers that do not touch, because nobody knows what was there.

/** A number, and the time that it stands for. */
export interface Span {
  from: number;
  to: number;
  value: number;
}

/** Spans that follow each other without a gap, as groups of them. */
export function joined(spans: Span[]): Span[][] {
  const groups: Span[][] = [];
  for (const span of spans) {
    const last = groups.at(-1);
    if (last?.at(-1)?.to === span.from) last.push(span);
    else groups.push([span]);
  }
  return groups;
}

/** The line over a group of spans, in a box as wide as the time and 100 high. */
export function line(spans: Span[], top: number): string {
  return spans.map(({ from, to, value }, at) => `${at === 0 ? "M" : "L"}${from} ${height(value, top)}H${to}`).join("");
}

/** The same with the ground under it. */
export function ground(spans: Span[], top: number): string {
  const [first, last] = [spans[0], spans.at(-1)];
  return first && last ? `${line(spans, top)}V100H${first.from}Z` : "";
}

/** From the top, because that is how a drawing counts. */
const height = (value: number, top: number) => Number((100 - share(value, top)).toFixed(2));

/** How high it stands, in a hundred parts of the chart. */
export const share = (value: number, top: number) => (top > 0 ? Math.min(100, (value / top) * 100) : 0);
