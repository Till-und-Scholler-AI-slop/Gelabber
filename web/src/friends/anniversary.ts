// A friendship's anniversary at the start of a DM (GEL-289), in the
// device's own calendar.

/** Whole years since `since` when `today` is its anniversary, else null.
 * Both are read as local dates. A friendship begun on 29 February counts on
 * 28 February in a year without one. */
export function anniversaryYears(
  since: string | Date,
  today: Date,
): number | null {
  const start = new Date(since);
  const years = today.getFullYear() - start.getFullYear();
  if (!(years >= 1)) return null;
  const month = start.getMonth();
  const day =
    month === 1 && start.getDate() === 29 && !isLeapYear(today.getFullYear())
      ? 28
      : start.getDate();
  return today.getMonth() === month && today.getDate() === day ? years : null;
}

const isLeapYear = (year: number) => new Date(year, 1, 29).getMonth() === 1;
