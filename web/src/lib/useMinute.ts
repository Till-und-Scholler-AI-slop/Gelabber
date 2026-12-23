import { useEffect, useState } from "react";

/** Now, again every minute while `ticking`, and right at each of `moments`
 * (milliseconds since 1970), so what changes then does not wait. */
export function useMinute(
  ticking: boolean,
  moments: readonly number[] = [],
): Date {
  const [now, setNow] = useState(() => new Date());
  const at = now.getTime();
  const next = Math.min(at + 60_000, ...moments.filter((ms) => ms > at));
  useEffect(() => {
    if (!ticking) return;
    const timer = window.setTimeout(
      () => setNow(new Date()),
      Math.max(0, next - Date.now()),
    );
    return () => window.clearTimeout(timer);
  }, [ticking, at, next]);
  return now;
}
