// The areas of `/settings/$area`. Each one is its own URL, so reloads, the
// back button and links from elsewhere (the call dialog, a profile card)
// reach it directly.

import type { SettingsScope } from "../components/settingsScope.ts";
import { matchesMediaQuery } from "../components/useMediaQuery.ts";
import { NAVIGATION_DRAWER_MAX_WIDTH } from "../components/WorkspaceNavigation.tsx";

// Labels and descriptions are in the `settings` catalog, as
// `group.<id>`, `area.<id>.label` and `area.<id>.description`.
export const SETTINGS_GROUPS = [{ id: "account" }, { id: "app" }] as const;

export type SettingsGroup = (typeof SETTINGS_GROUPS)[number]["id"];

export const SETTINGS_AREAS = [
  {
    id: "profile",
    scope: "account",
    group: "account",
  },
  {
    id: "security",
    scope: "account",
    group: "account",
  },
  // Only while the instance takes feedback (`GET /api/feedback/status`).
  {
    id: "feedback",
    scope: "account",
    group: "account",
  },
  {
    id: "blocked",
    scope: "account",
    group: "account",
  },
  {
    id: "appearance",
    group: "app",
  },
  {
    id: "chat",
    group: "app",
  },
  {
    id: "themes",
    scope: "account",
    group: "app",
  },
  {
    id: "audio",
    scope: "device",
    group: "app",
  },
  {
    id: "video",
    scope: "device",
    group: "app",
  },
  {
    id: "shortcuts",
    scope: "device",
    group: "app",
  },
  {
    id: "notifications",
    group: "app",
  },
  {
    id: "privacy",
    group: "app",
  },
  {
    id: "advanced",
    scope: "account",
    group: "app",
  },
  // Last: installing is done once; About is reference.
  {
    id: "app",
    group: "app",
  },
  {
    id: "about",
    group: "app",
  },
] as const satisfies readonly {
  id: string;
  group: SettingsGroup;
  /** Set when every setting of the area is kept in the same place; mixed
   * areas tag each group instead. */
  scope?: SettingsScope;
}[];

export type SettingsArea = (typeof SETTINGS_AREAS)[number]["id"];
export type SettingsAreaInfo = (typeof SETTINGS_AREAS)[number];

/** Where `/settings` leads, and the gear the first time. */
export const DEFAULT_SETTINGS_AREA: SettingsArea = "appearance";

/** The area the gear and Strg+, open (GEL-210): Audio during a call, else
 * the one visited last on this device, while the navigation lists it. */
export function entrySettingsArea(
  inCall: boolean,
  last: string | undefined,
  feedback: boolean,
): SettingsArea {
  if (inCall) return "audio";
  return (
    visibleSettingsAreas(feedback).find((area) => area.id === last)?.id ??
    DEFAULT_SETTINGS_AREA
  );
}

/**
 * The sections of the long areas, one per heading: `/settings/audio#output`
 * opens there with the focus on it (settingsSection.ts). The desktop app
 * takes the same addresses, so the ids stay.
 */
export const SETTINGS_SECTIONS = {
  appearance: ["language", "color-scheme", "view", "messages"],
  audio: ["input", "output", "voice-processing", "diagnostics"],
  video: ["camera", "live"],
  notifications: ["messages", "reactions", "live", "servers", "lock-screen"],
  privacy: ["requests", "saved-conversations", "trusted-domains"],
  security: ["password", "passkeys", "two-factor", "devices", "delete-account"],
} as const satisfies Partial<Record<SettingsArea, readonly string[]>>;

export type SettingsSection =
  (typeof SETTINGS_SECTIONS)[keyof typeof SETTINGS_SECTIONS][number];

/**
 * Old area ids that still reach their page. The areas had German ids until
 * GEL-257, and mails already sent link to them, so these stay. "Profilkarte"
 * became part of "Profil" in v0.15 (GEL-101).
 */
const SETTINGS_AREA_ALIASES: ReadonlyMap<string, SettingsArea> = new Map([
  ["profil", "profile"],
  ["profilkarte", "profile"],
  ["konto", "security"],
  ["blockiert", "blocked"],
  ["darstellung", "appearance"],
  ["benachrichtigungen", "notifications"],
]);

/** The area an old id now leads to, if it is one. */
export function settingsAreaAlias(id: string): SettingsArea | undefined {
  return SETTINGS_AREA_ALIASES.get(id);
}

export function isSettingsArea(value: unknown): value is SettingsArea {
  return SETTINGS_AREAS.some((area) => area.id === value);
}

export function settingsArea(id: SettingsArea): SettingsAreaInfo {
  return SETTINGS_AREAS.find((area) => area.id === id)!;
}

/**
 * The areas listed in the navigation. "App" is always there: once the web
 * app is installed it says so and still offers the desktop app. "Feedback"
 * only while the instance takes feedback.
 */
export function visibleSettingsAreas(feedback: boolean): SettingsAreaInfo[] {
  return SETTINGS_AREAS.filter((area) => area.id !== "feedback" || feedback);
}

/**
 * Up to this width the workspace sidebar is a closed drawer, so `/settings`
 * is a list of the areas and each area a screen of its own.
 */
export const SETTINGS_LIST_QUERY = `(max-width: ${NAVIGATION_DRAWER_MAX_WIDTH}px)`;

export function settingsListFirst(): boolean {
  return (
    typeof window !== "undefined" && matchesMediaQuery(SETTINGS_LIST_QUERY)
  );
}

declare module "@tanstack/history" {
  interface HistoryState {
    /** Set by the phone list of settings areas, so its back button can
     * return to the list instead of stacking it again. */
    settingsList?: boolean;
    /** When the quick switcher led to a section: the router does not move
     * for the address already open, and the section opens again. */
    sectionAsked?: number;
  }
}
