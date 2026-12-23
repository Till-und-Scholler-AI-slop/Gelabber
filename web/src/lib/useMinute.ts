import { useEffect, useState } from "react";

/** Now, again every minute while `ticking`, and right at each of `moments`
 * (milliseconds since 1970), so what changes then does not wait. */
export function useMinute(
  ticking: boolean,
  moments: readonly number[] = [],
): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    if (!ticking) return;
    const timer = window.setInterval(() => setNow(new Date()), 60_000);
    return () => window.clearInterval(timer);
  }, [ticking]);
  const at = now.getTime();
  // Later ones come up as the minutes pass.
  const next = Math.min(...moments.filter((ms) => ms > at));
  useEffect(() => {
    const wait = next - Date.now();
    if (!ticking || wait > 60_000) return;
    const timer = window.setTimeout(
      () => setNow(new Date()),
      Math.max(0, wait),
    );
    return () => window.clearTimeout(timer);
  }, [ticking, at, next]);
  return now;
}
