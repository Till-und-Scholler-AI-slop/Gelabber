import { useEffect, useState } from "react";

/** Now, again every minute while `ticking`. */
export function useMinute(ticking: boolean): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    if (!ticking) return;
    const timer = window.setInterval(() => setNow(new Date()), 60_000);
    return () => window.clearInterval(timer);
  }, [ticking]);
  return now;
}
