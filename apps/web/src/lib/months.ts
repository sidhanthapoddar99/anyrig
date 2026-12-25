// The months that a page can be asked for. They are names on a calendar, so no time zone may move them.

const SHOWN = 12;
const name = new Intl.DateTimeFormat("en-GB", { month: "long", year: "numeric" });

/** This month and the ones before it, newest first. The value is what the service reads, such as `2026-12`. */
export function lastMonths(now: number): { value: string; label: string }[] {
  const today = new Date(now);
  return Array.from({ length: SHOWN }, (_, back) => {
    const month = new Date(today.getFullYear(), today.getMonth() - back, 1);
    const value = `${month.getFullYear()}-${String(month.getMonth() + 1).padStart(2, "0")}`;
    return { value, label: name.format(month) };
  });
}
