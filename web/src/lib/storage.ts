/** What this browser keeps under `key`; null when it keeps nothing, or when
 * storage is blocked. */
export function readStored(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

/** Keeps `value` in this browser, null removes it. With storage blocked or
 * full nothing is kept: the caller's own state holds until the page goes. */
export function writeStored(key: string, value: string | null): void {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    /* See above. */
  }
}
