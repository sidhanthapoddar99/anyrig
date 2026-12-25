// Time as text, written as the program writes it: a page has the service's own sentences beside these. Its
// parts are joined by spaces that never break, because "2h 23m" over two lines reads as two times. A day begins at midnight where this browser is, which is the computer anyrig runs on.

const JOIN = "\u00a0";
const SECOND = 1000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const clock = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });
const date = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });
const dateAndYear = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric" });
const full = new Intl.DateTimeFormat("en-GB", { dateStyle: "full", timeStyle: "medium" });

/** Its two largest parts: `45s`, `4m 12s`, `28m`, `2h 24m`, `3d 5h`. A negative time counts as none. */
export function length(milliseconds: number): string {
  const time = Math.max(0, milliseconds);
  const minutes = Math.floor(time / MINUTE);
  if (time < MINUTE) return `${Math.floor(time / SECOND)}s`;
  if (minutes < 10) return `${minutes}m${JOIN}${padded((time % MINUTE) / SECOND)}s`;
  if (time < HOUR) return `${minutes}m`;
  if (time < DAY) return `${Math.floor(time / HOUR)}h${JOIN}${padded((time % HOUR) / MINUTE)}m`;
  return `${Math.floor(time / DAY)}d${JOIN}${Math.floor((time % DAY) / HOUR)}h`;
}

const padded = (part: number) => String(Math.floor(part)).padStart(2, "0");

const whole = (text: string) => text.replaceAll(" ", JOIN);

/** The time between two moments of the service. */
export const between = (from: string, to: string) => length(Date.parse(to) - Date.parse(from));

export const ago = (moment: string, now: number) => {
  const time = now - Date.parse(moment);
  return time < 5 * SECOND ? "just now" : `${length(time)} ago`;
};

/** `in 28m`, or how long ago it was. */
export const from = (moment: string, now: number) => {
  const time = Date.parse(moment) - now;
  return time > 0 ? `in ${length(time)}` : ago(moment, now);
};

/** `today 14:05`, `tomorrow 02:10`, `24 Dec 14:05`, and the year when it is another one. */
export function when(moment: string, now: number): string {
  const then = new Date(moment);
  const today = new Date(now);
  const days = Math.round((midnight(then) - midnight(today)) / DAY);
  const near: Record<number, string> = { [-1]: "yesterday", 0: "today", 1: "tomorrow" };
  const day = near[days] ?? (then.getFullYear() === today.getFullYear() ? date : dateAndYear).format(then);
  return whole(`${day} ${clock.format(then)}`);
}

const midnight = (day: Date) => new Date(day.getFullYear(), day.getMonth(), day.getDate()).getTime();

/** The whole date and time, for a tooltip. */
export const exactly = (moment: string) => full.format(new Date(moment));

/** `2026-12-25` as `25 Dec`. It is a day and no moment, so no time zone may move it. */
export function dayName(day: string): string {
  const [year, month, number] = day.split("-").map(Number);
  return whole(date.format(new Date(year ?? 0, (month ?? 1) - 1, number ?? 1)));
}

/**
 * A sentence of the service, whose times and dates then never break over two lines: `Fri 25 Dec 2026, 16:05`,
 * `3h 00m`, `last 24 hours`.
 */
export const unbroken = (text: string) =>
  text.replace(/\w{3} \d{1,2} \w{3} \d{4}, \d{2}:\d{2}( [ap]m)?|\d+[dhm] \d+[hms]\b|last 24 hours/gi, whole);
