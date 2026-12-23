// Where closing settings leads, and which Esc press closes them. The router
// records the last workspace place (routes.tsx), so every link into settings
// has its way back.

const SETTINGS = /^(?:\/settings(?:\/[^/]+)?|\/s\/[^/]+\/settings)\/?$/;
const WORKSPACE =
  /^\/(?:s\/[^/]+(?:\/c\/[^/]+|\/whiteboard)?|d(?:\/[^/]+)?|discover|join-requests|operator(?:\/[^/]+)?)?\/?$/;

/** `/settings`, `/settings/<area>` and `/s/<id>/settings`. */
export function isSettingsPath(pathname: string): boolean {
  return SETTINGS.test(pathname);
}

/** A workspace page settings can return to. */
export function isWorkspacePlace(pathname: string): boolean {
  return WORKSPACE.test(pathname);
}

/**
 * The origin after a navigation resolved at `pathname` (`href` adds search
 * and hash): settings keep it, a workspace place replaces it, anything else
 * (login, an invite) clears it, so no account returns to another one's place.
 */
export function nextSettingsOrigin(
  previous: string | null,
  pathname: string,
  href: string,
): string | null {
  if (isSettingsPath(pathname)) return previous;
  return isWorkspacePlace(pathname) ? href : null;
}

let origin: string | null = null;

export function recordSettingsOrigin(pathname: string, href: string): void {
  origin = nextSettingsOrigin(origin, pathname, href);
}

/** Where settings were opened from; `null` when the page loaded on them. */
export function settingsOrigin(): string | null {
  return origin;
}

/** Where server settings close without an origin. */
export function serverSettingsFallback(
  serverId: string,
  lastChannelId: string | undefined,
): string {
  return lastChannelId ? `/s/${serverId}/c/${lastChannelId}` : `/s/${serverId}`;
}

/** Whether this Esc press closes settings. `modalOpen`: a modal dialog has
 * it first. A focused `<select>` may have its list open. */
export function escapeClosesSettings(
  event: {
    key: string;
    repeat: boolean;
    isComposing: boolean;
    defaultPrevented: boolean;
    shiftKey: boolean;
    ctrlKey: boolean;
    metaKey: boolean;
    altKey: boolean;
    target: EventTarget | null;
  },
  modalOpen: boolean,
): boolean {
  return (
    event.key === "Escape" &&
    !event.repeat &&
    !event.isComposing &&
    !event.defaultPrevented &&
    !event.shiftKey &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.altKey &&
    !modalOpen &&
    (event.target as Partial<Element> | null)?.tagName !== "SELECT"
  );
}
