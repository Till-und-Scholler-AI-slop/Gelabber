// What changed for members, by version (GEL-286): `notes.json`, newest
// first, written at each release. This browser remembers the newest version
// it has run, so after an update it can say once what is new.

import { APP_VERSION } from "../version.ts";
import notesFile from "./notes.json";

export type WhatsNewEntry = { version: string; de: string; en: string };

export const WHATS_NEW: readonly WhatsNewEntry[] = notesFile;

/** The id of "Was ist neu" in Settings → Über, and the hash that leads there. */
export const WHATS_NEW_SECTION = "whats-new";

const SEEN_KEY = "gelabber.whatsNew";

type Version = readonly [number, number, number];

function parseVersion(text: string): Version | null {
  const match = /^(\d+)\.(\d+)\.(\d+)$/.exec(text);
  return match ? [Number(match[1]), Number(match[2]), Number(match[3])] : null;
}

function compare(a: Version, b: Version): number {
  return a[0] - b[0] || a[1] - b[1] || a[2] - b[2];
}

/** The entries up to `current`, newest first: what this version can list. */
export function entriesUpTo(
  notes: readonly WhatsNewEntry[],
  current: string,
): WhatsNewEntry[] {
  const upper = parseVersion(current);
  if (!upper) return [];
  return notes.filter((entry) => {
    const version = parseVersion(entry.version);
    return version !== null && compare(version, upper) <= 0;
  });
}

/**
 * The entries newer than `lastSeen` and no newer than `current`, newest
 * first. Nothing seen yet is a first run here, which has nothing to catch
 * up on.
 */
export function unseenEntries(
  notes: readonly WhatsNewEntry[],
  lastSeen: string | null,
  current: string,
): WhatsNewEntry[] {
  const seen = lastSeen === null ? null : parseVersion(lastSeen);
  if (!seen) return [];
  return entriesUpTo(notes, current).filter(
    (entry) => compare(parseVersion(entry.version)!, seen) > 0,
  );
}

/**
 * The newest entry this browser has not been told about, or null, and from
 * now on `current` counts as seen. A downgrade keeps the newer version, so
 * its notes do not come again. Where the browser keeps nothing, it stays
 * quiet rather than repeat itself on every visit.
 */
export function takeWhatsNewNotice(
  current: string = APP_VERSION,
  notes: readonly WhatsNewEntry[] = WHATS_NEW,
): WhatsNewEntry | null {
  const running = parseVersion(current);
  if (!running) return null;
  let lastSeen: string | null;
  try {
    lastSeen = localStorage.getItem(SEEN_KEY);
    const seen = lastSeen === null ? null : parseVersion(lastSeen);
    if (!seen || compare(seen, running) < 0)
      localStorage.setItem(SEEN_KEY, current);
  } catch {
    return null;
  }
  return unseenEntries(notes, lastSeen, current)[0] ?? null;
}
