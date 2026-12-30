// The pages of `/settings/$area`. Each one is its own URL, so reloads, the
// back button and links from elsewhere (the call dialog, a profile card)
// reach it directly. The desktop app has the same ones
// (desktop/ui/src/screens/settings/pages.rs).

import { matchesMediaQuery } from "../components/useMediaQuery.ts";
import { NAVIGATION_DRAWER_MAX_WIDTH } from "../components/WorkspaceNavigation.tsx";

// The labels are in the `settings` catalog, as `group.<id>` and
// `area.<id>.label`.
export const SETTINGS_GROUPS = [
  { id: "account", areas: ["profile", "security", "privacy"] },
  {
    id: "app",
    areas: ["notifications", "media", "appearance", "shortcuts", "app"],
  },
] as const;

/** Pages behind a row of another one, which stays lit in the navigation. */
const PARENTS = {
  devices: "security",
  sounds: "notifications",
  diagnostics: "media",
  themes: "appearance",
  // Only while the instance takes feedback (`GET /api/feedback/status`).
  feedback: "app",
} as const;

type MainArea = (typeof SETTINGS_GROUPS)[number]["areas"][number];
export type SettingsArea = MainArea | keyof typeof PARENTS;

/** Every page, each followed by those behind it. */
export const SETTINGS_AREAS: readonly SettingsArea[] = SETTINGS_GROUPS.flatMap(
  ({ areas }) =>
    areas.flatMap((area): SettingsArea[] => [
      area,
      ...(Object.keys(PARENTS) as (keyof typeof PARENTS)[]).filter(
        (page) => PARENTS[page] === area,
      ),
    ]),
);

/** The page a sub-page is behind. */
export function settingsParent(area: SettingsArea): MainArea | undefined {
  return area in PARENTS ? PARENTS[area as keyof typeof PARENTS] : undefined;
}

/** Where `/settings` leads, and the gear the first time. */
export const DEFAULT_SETTINGS_AREA: SettingsArea = "appearance";

/** The page the gear and Strg+, open (GEL-210): sound and video during a
 * call, else the one visited last on this device, while there is one. */
export function entrySettingsArea(
  inCall: boolean,
  last: string | undefined,
  feedback: boolean,
): SettingsArea {
  if (inCall) return "media";
  const area = last === undefined ? undefined : settingsPlace(last, "")?.area;
  return area && settingsAreas(feedback).includes(area)
    ? area
    : DEFAULT_SETTINGS_AREA;
}

/** A page and the setting on it that an address names after its "#". */
type Place = { area: SettingsArea; part: string };

/**
 * Where an address leads now. The areas had German ids until GEL-257, and
 * eight pages took the place of fifteen in v0.34 (GEL-919); mails already
 * sent and older desktop apps still link to the old ones, so these stay.
 */
export function settingsPlace(id: string, part: string): Place | undefined {
  const to = (area: SettingsArea, at = part): Place => ({ area, part: at });
  switch (id) {
    case "profil":
    case "profilkarte":
      return to("profile");
    case "konto":
    case "security":
      if (part === "devices") return to("devices", "");
      // A code to approve (auth/deviceSignIn.ts `approvalTarget`).
      return to(part.startsWith("device=") ? "devices" : "security");
    case "blockiert":
    case "blocked":
      return to("privacy", "blocked");
    case "appearance":
    case "darstellung":
      return part === "language" ? to("app") : to("appearance");
    case "chat":
      return to("appearance", "messages");
    case "audio":
    case "media":
      if (part === "diagnostics") return to("diagnostics", "");
      if (part === "call-sounds") return to("sounds", "");
      return to("media");
    case "video":
      return to("media", part || "camera");
    case "notifications":
    case "benachrichtigungen":
      return part === "lock-screen" ? to("privacy") : to("notifications");
    case "advanced":
      return to("app", "support");
    case "about":
      return to("app", "about");
    default:
      return isSettingsArea(id) ? to(id) : undefined;
  }
}

export function isSettingsArea(value: unknown): value is SettingsArea {
  return SETTINGS_AREAS.some((area) => area === value);
}

/** The pages there are: "Feedback" only while the instance takes it. */
export function settingsAreas(feedback: boolean): SettingsArea[] {
  return SETTINGS_AREAS.filter((area) => area !== "feedback" || feedback);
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
    /** When a search led to a setting: the router does not move for the
     * address already open, and the setting shows again. */
    sectionAsked?: number;
    /** The setting on a page of the server settings to go to. */
    serverSetting?: string;
  }
}
