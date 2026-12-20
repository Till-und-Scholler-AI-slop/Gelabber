// How long people have been in a voice channel (GEL-162).

import { useEffect, useState } from "react";

const SECOND = 1000;

/** "0:07", "12:34", "1:02:10". */
export function formatCallDuration(ms: number): string {
  const total = Math.max(0, Math.floor(ms / SECOND));
  const two = (value: number) => String(value).padStart(2, "0");
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor(total / 60) % 60;
  const seconds = two(total % 60);
  return hours > 0
    ? `${hours}:${two(minutes)}:${seconds}`
    : `${minutes}:${seconds}`;
}

/** The duration since `startedAt` (this device's clock), on time every
 * second; `null` while there is none. */
export function useCallDuration(startedAt: number | null): string | null {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (startedAt === null) return;
    let timer = 0;
    const tick = () => {
      const time = Date.now();
      setNow(time);
      const part = (((time - startedAt) % SECOND) + SECOND) % SECOND;
      timer = window.setTimeout(tick, SECOND - part);
    };
    tick();
    return () => window.clearTimeout(timer);
  }, [startedAt]);
  return startedAt === null ? null : formatCallDuration(now - startedAt);
}
