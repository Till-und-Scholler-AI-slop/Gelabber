// GEL-290: being in a call outlives a reload. The tab keeps the call it is
// in, in sessionStorage (per tab, so a second tab never takes the call
// over), and marks it when the page goes away. A page that finds such a
// mark from the last five minutes joins that call again.

/** How long after the page went away a reload still rejoins its call. */
export const REJOIN_WINDOW_MS = 5 * 60_000;

const KEY = "gelabber.voice.call";

export type CallIntent = {
  userId: string;
  serverId: string;
  channelId: string;
  channelName: string;
  /** The microphone choice, without deafen. */
  muted: boolean;
  deafened: boolean;
  /** When the page went away in this call; `null` while it is still here.
   * A duplicated tab copies the storage of a page that is still here, so
   * it finds `null` and does not join a second time. */
  awayAt: number | null;
};

function storage(): Storage | null {
  try {
    return window.sessionStorage;
  } catch {
    return null;
  }
}

function read(): CallIntent | null {
  try {
    const raw = storage()?.getItem(KEY);
    if (!raw) return null;
    const value = JSON.parse(raw) as Partial<CallIntent>;
    const text = (v: unknown): v is string =>
      typeof v === "string" && v.length > 0;
    if (
      !text(value.userId) ||
      !text(value.serverId) ||
      !text(value.channelId) ||
      typeof value.channelName !== "string" ||
      typeof value.muted !== "boolean" ||
      typeof value.deafened !== "boolean" ||
      (value.awayAt !== null && typeof value.awayAt !== "number")
    )
      return null;
    return value as CallIntent;
  } catch {
    return null;
  }
}

function write(intent: CallIntent | null): void {
  try {
    if (intent) storage()?.setItem(KEY, JSON.stringify(intent));
    else storage()?.removeItem(KEY);
  } catch {
    /* Storage full or blocked: the call just does not outlive a reload. */
  }
}

/** The call this tab is in now; `null` once it ended, for any reason. */
export function keepCallIntent(
  intent: Omit<CallIntent, "awayAt"> | null,
): void {
  write(intent && { ...intent, awayAt: null });
  syncLeaveGuard(intent !== null);
}

/**
 * The call to join again after a reload, at most once: the intent is gone
 * after this, whatever it says. Only a page that went away in the call,
 * not long ago, by the same account.
 */
export function takeCallIntent(
  userId: string,
  now = Date.now(),
): CallIntent | null {
  const intent = read();
  write(null);
  if (
    !intent ||
    intent.userId !== userId ||
    intent.awayAt === null ||
    now - intent.awayAt < 0 ||
    now - intent.awayAt > REJOIN_WINDOW_MS
  )
    return null;
  return intent;
}

/** The page whose leaving is guarded, while in a call. */
let guarded: Window | null = null;

/** For a reload the page asked about itself: the browser need not ask
 * again. The call still comes back after it. */
export function allowLeave(): void {
  guarded?.removeEventListener("beforeunload", confirmLeave);
}

/** The browser asks before a reload or close ends the call. Its own words:
 * browsers no longer show a page's text there. */
function confirmLeave(event: BeforeUnloadEvent): void {
  event.preventDefault();
  // Older Chromium and Safari ask only with a return value.
  event.returnValue = "";
}

function markAway(): void {
  const intent = read();
  if (intent) write({ ...intent, awayAt: Date.now() });
}

function markBack(event: Event): void {
  // Back from the back/forward cache: the page and its call are still here.
  if (!(event as PageTransitionEvent).persisted) return;
  const intent = read();
  if (intent) write({ ...intent, awayAt: null });
}

/** Listeners only during a call: an unload listener keeps a page out of
 * the back/forward cache. */
function syncLeaveGuard(inCall: boolean): void {
  const page = inCall && typeof window !== "undefined" ? window : null;
  if (page === guarded) return;
  guarded?.removeEventListener("beforeunload", confirmLeave);
  guarded?.removeEventListener("pagehide", markAway);
  guarded?.removeEventListener("pageshow", markBack);
  guarded = page;
  page?.addEventListener("beforeunload", confirmLeave);
  page?.addEventListener("pagehide", markAway);
  page?.addEventListener("pageshow", markBack);
}
