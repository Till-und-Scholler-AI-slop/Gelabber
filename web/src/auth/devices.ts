// The signed-in devices of an account (#519): `GET /api/auth/sessions`,
// `DELETE /api/auth/sessions/{id}` and `POST /api/auth/sessions/revoke-others`
// (GEL-139), and how Sicherheit words a device.

import { useQuery, type QueryClient } from "@tanstack/react-query";

import { ApiError, api } from "../api/client.ts";
import { logOut } from "../components/logout.tsx";
import { translate } from "../i18n/catalog.ts";
import { account } from "../i18n/catalogs/account.ts";
import { formatDate } from "../i18n/format.ts";

export type DeviceClient =
  "desktop" | "firefox" | "chrome" | "edge" | "safari" | "browser" | "unknown";

export type DeviceOs =
  "linux" | "windows" | "macos" | "android" | "ios" | "other";

/** One live session of the account, as the API lists it. */
export type DeviceSession = {
  id: string;
  client: DeviceClient;
  os: DeviceOs;
  /** "133" of a browser, "0.22" of the desktop app; null when unknown. */
  version: string | null;
  created_at: string;
  last_used_at: string;
  current: boolean;
  /** A device the account did not use before, for a day after its sign-in. */
  new: boolean;
};

/** Live sessions: the current one first, then by last use. */
export async function listSessions(
  signal?: AbortSignal,
): Promise<DeviceSession[]> {
  const body = await api<{ sessions: DeviceSession[] }>(
    "/auth/sessions",
    signal ? { signal } : {},
  );
  return body.sessions;
}

/**
 * Signs another device of the account out (204). It needs the current
 * password; an account without one sends none and needs a recent sign-in
 * (`403 reauth_required`).
 */
export async function revokeSession(
  id: string,
  currentPassword: string,
): Promise<void> {
  await api<null>(`/auth/sessions/${encodeURIComponent(id)}`, {
    method: "DELETE",
    body: { current_password: currentPassword },
  });
}

/** Signs out every device of the account but this one (204), with the
 * same check as [`revokeSession`]. */
export async function revokeOtherSessions(
  currentPassword: string,
): Promise<void> {
  await api<null>("/auth/sessions/revoke-others", {
    method: "POST",
    body: { current_password: currentPassword },
  });
}

export function sessionsKey(userId: string) {
  return ["auth", "sessions", userId] as const;
}

/** The signed-in devices, for "Sicherheit". */
export function useSessions(userId: string) {
  return useQuery({
    queryKey: sessionsKey(userId),
    queryFn: ({ signal }) => listSessions(signal),
  });
}

/** "Abmelden" on this device's row: as the user panel does, question
 * included. */
export async function signOutHere(): Promise<"signedOutHere" | "stayed"> {
  return (await logOut()) ? "signedOutHere" : "stayed";
}

/**
 * Signs out another device, or with `"others"` every device but this one,
 * once the password dialog was confirmed, and fetches the list again. A
 * device that is gone already (expired, or signed out elsewhere) only
 * refreshes the list. Any other failure leaves the list as it is.
 */
export async function signOutDevices(
  target: { id: string } | "others",
  currentPassword: string,
  userId: string,
  queryClient: QueryClient,
): Promise<void> {
  try {
    if (target === "others") await revokeOtherSessions(currentPassword);
    else await revokeSession(target.id, currentPassword);
  } catch (error) {
    if (!(error instanceof ApiError && error.code === "not_found")) throw error;
  }
  // Pending until the list no longer has the rows.
  await queryClient.invalidateQueries({ queryKey: sessionsKey(userId) });
}

/**
 * Whether a failed sign-out belongs in the password dialog (the password
 * is missing or wrong, the API wants a fresh sign-in, or too many guesses)
 * rather than on the row: there the devices are still signed in.
 */
export function failsInDialog(error: unknown): boolean {
  return (
    error instanceof ApiError &&
    (error.code === "validation_failed" ||
      error.code === "reauth_required" ||
      error.code === "rate_limited")
  );
}

// Product and system names are the same in every language.
export const OS_NAMES: Record<Exclude<DeviceOs, "other">, string> = {
  linux: "Linux",
  windows: "Windows",
  macos: "macOS",
  android: "Android",
  ios: "iOS",
};

const CLIENT_NAMES: Record<
  Exclude<DeviceClient, "browser" | "unknown">,
  string
> = {
  desktop: "Gelabber",
  firefox: "Firefox",
  chrome: "Chrome",
  edge: "Edge",
  safari: "Safari",
};

/**
 * "Gelabber 0.22 für Linux", "Firefox 133 unter Windows", "Browser unter
 * Android"; without a known version or system it leaves that out, and
 * "Unbekanntes Gerät" for a client the server could not tell.
 */
export function deviceLabel(
  device: Pick<DeviceSession, "client" | "os" | "version">,
) {
  const { client, os, version } = device;
  if (client === "unknown") return translate(account, "devices.unknown");
  const name =
    client === "browser"
      ? translate(account, "devices.browser")
      : CLIENT_NAMES[client];
  const app = version ? `${name} ${version}` : name;
  if (os === "other") return app;
  return client === "desktop"
    ? translate(account, "devices.desktop", { app, os: OS_NAMES[os] })
    : translate(account, "devices.browserOn", {
        browser: app,
        os: OS_NAMES[os],
      });
}

const DAY_MS = 24 * 60 * 60 * 1000;

/** Local midnight of a time, as a day number that ignores DST shifts. */
function localDay(time: Date): number {
  return Math.round(
    Date.UTC(time.getFullYear(), time.getMonth(), time.getDate()) / DAY_MS,
  );
}

/**
 * "Zuletzt aktiv: …". The API's time is accurate to an hour at most, so
 * only the local calendar day is named; this device is "gerade eben".
 */
export function lastActiveLabel(
  session: Pick<DeviceSession, "last_used_at" | "current">,
  now: Date = new Date(),
): string {
  const when = session.current
    ? translate(account, "devices.lastActive.now")
    : dayWords(new Date(session.last_used_at), now);
  return translate(account, "devices.lastActive", { when });
}

/** The line under a device: "Angemeldet am 3. Mai 2026 · Zuletzt aktiv:
 * gestern". Two sessions of one browser differ in the first date. */
export function sessionLine(
  session: Pick<DeviceSession, "created_at" | "last_used_at" | "current">,
  now: Date = new Date(),
): string {
  const signedIn = translate(account, "devices.signedIn", {
    date: formatDate(session.created_at),
  });
  return `${signedIn} · ${lastActiveLabel(session, now)}`;
}

function dayWords(time: Date, now: Date): string {
  const days = localDay(now) - localDay(time);
  if (Number.isNaN(days) || days <= 0)
    return translate(account, "devices.lastActive.today");
  if (days === 1) return translate(account, "devices.lastActive.yesterday");
  return translate(account, "devices.lastActive.daysAgo", { count: days });
}
