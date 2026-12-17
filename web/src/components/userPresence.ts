import type { PresenceStatus } from "../ws/protocol.ts";
import {
  modeAt,
  modeLabel,
  type ModeState,
  type OwnPresence,
} from "../presence/mode.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";

/** "Online", "Abwesend", "Nicht stören", "Unsichtbar" or "Offline", in the
 * language shown now. */
export function presenceLabel(presence: OwnPresence): string {
  return translate(shell, `presence.${presence}`);
}

/**
 * Your own presence: as the server in view sees it, else as any server
 * does. Someone using the app is online until a server says otherwise.
 */
export function ownPresence(
  byServer: Record<string, Record<string, PresenceStatus>>,
  userId: string,
  contextId: string | undefined,
): PresenceStatus {
  const inContext = contextId ? byServer[contextId]?.[userId] : undefined;
  if (inContext) return inContext;
  for (const members of Object.values(byServer))
    if (members[userId]) return members[userId];
  return "o";
}

/** Your presence in words: "Nicht stören bis 18:30" while a mode with an
 * end lasts (GEL-199), else the presence's name. */
export function presenceLine(
  presence: OwnPresence,
  mode: ModeState,
  now = Date.now(),
): string {
  return mode.until !== null && modeAt(mode, now) !== "auto"
    ? modeLabel(mode, now)
    : presenceLabel(presence);
}

/** The line under your name: presence, then the status text if there is one. */
export function panelSubtitle(
  presence: string,
  statusText: string | null | undefined,
): string {
  return statusText ? `${presence} · ${statusText}` : presence;
}
