// The value of an `<input type="datetime-local">`: a date and time in this
// device's time zone, without saying which.

const pad = (value: number) => String(value).padStart(2, "0");

/** A moment as such a value. */
export function localDateTime(at: Date): string {
  return `${String(at.getFullYear()).padStart(4, "0")}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}T${pad(at.getHours())}:${pad(at.getMinutes())}`;
}

/** The moment such a value names; null when empty or not a time. */
export function fromLocalDateTime(value: string): Date | null {
  if (!value) return null;
  const at = new Date(value);
  return Number.isNaN(at.getTime()) ? null : at;
}
