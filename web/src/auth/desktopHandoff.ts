// The desktop app's passkey sign-in (GEL-262). The app opens
// `/passkey-sign-in?port=&state=&challenge=` in the system browser; the page
// signs in with a passkey there and hands the result to the app's loopback
// address, which the API answers. This browser's own session stays as it is.

/** What the app put in the address, as `login/finish` takes it. */
export type DesktopHandoff = { port: number; state: string; challenge: string };

/** The search of `/passkey-sign-in` as the router keeps it. */
export type DesktopSearch = {
  port?: number;
  state?: string;
  challenge?: string;
};

// The API's own checks (`desktop_fields` in backend/api/src/auth/oidc).
const STATE = /^[A-Za-z0-9._~-]{43,128}$/;
const CHALLENGE = /^[A-Za-z0-9_-]{43}$/;

export function validateDesktopSearch(
  search: Record<string, unknown>,
): DesktopSearch {
  const out: DesktopSearch = {};
  const port = Number(search.port);
  if (Number.isInteger(port)) out.port = port;
  if (typeof search.state === "string") out.state = search.state;
  if (typeof search.challenge === "string") out.challenge = search.challenge;
  return out;
}

/** The handoff, or `null` for an address the app did not make whole. */
export function desktopHandoff(search: DesktopSearch): DesktopHandoff | null {
  const { port, state, challenge } = search;
  if (port === undefined || port < 1024 || port > 65_535) return null;
  if (!state || !STATE.test(state)) return null;
  if (!challenge || !CHALLENGE.test(challenge)) return null;
  return { port, state, challenge };
}

/** Leaves for the app's loopback address the API answered. */
export function openApp(redirect: string): void {
  window.location.assign(redirect);
}
