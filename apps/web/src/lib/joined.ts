/**
 * A text of the service whose sizes and days never break over two lines, such as `19.3 GB` or `in 94 days`. Between
 * other words it still breaks.
 */
export const joined = (text: string) => text.replace(/(\d) (?=(?:B|kB|MB|GB|TB|days?)\b)/g, "$1\u00a0");
