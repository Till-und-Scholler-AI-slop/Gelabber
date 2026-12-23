import { create } from "zustand";

import { isSaturation, type Saturation } from "../theme/model.ts";

const STORAGE_KEY = "gelabber.interface";

/**
 * The text sizes, smallest first. The keys are what is stored, so the
 * three older ones keep their names: `compact` is the normal size and the
 * default.
 */
export const UI_SCALES = [
  { key: "75", factor: 0.75 },
  { key: "90", factor: 0.9 },
  { key: "compact", factor: 1 },
  { key: "standard", factor: 1.125 },
  { key: "large", factor: 1.25 },
  { key: "150", factor: 1.5 },
  { key: "175", factor: 1.75 },
  { key: "200", factor: 2 },
] as const;
export type UiScale = (typeof UI_SCALES)[number]["key"];

export function scaleFactor(scale: UiScale): number {
  return UI_SCALES.find((step) => step.key === scale)?.factor ?? 1;
}

/** Up to this factor a text size is drawn in any window. */
const ALWAYS_DRAWN = 1.25;
/** A larger one leaves at least this much width, in the page's pixels. */
const MIN_PAGE_WIDTH = 320;

/**
 * The text size the page is drawn at: the chosen one, or the largest
 * smaller step that leaves the window `MIN_PAGE_WIDTH` of room. The choice
 * stays stored, so a wider window brings it back. `windowWidth` is in CSS
 * pixels at text size 1, as `innerWidth` measures it.
 */
export function drawnScale(chosen: UiScale, windowWidth: number): UiScale {
  const limit = scaleFactor(chosen);
  return (
    UI_SCALES.findLast(
      (step) =>
        step.factor <= limit &&
        (step.factor <= ALWAYS_DRAWN ||
          windowWidth / step.factor >= MIN_PAGE_WIDTH),
    )?.key ?? "compact"
  );
}

/** When a spoiler shows without a click (GEL-112). `moderated`: on servers
 * where the person has `manage_messages`. */
export const SPOILER_CHOICES = ["click", "moderated", "always"] as const;
export type SpoilerChoice = (typeof SPOILER_CHOICES)[number];

/**
 * Whether animations play (GEL-252). `system` follows the device, `reduce`
 * stops them all, `full` plays them even where the device asks for less.
 */
export const MOTION_CHOICES = ["system", "reduce", "full"] as const;
export type MotionChoice = (typeof MOTION_CHOICES)[number];

/** The colour variants of the app icon (GEL-214) and their pictures, which
 * web/scripts/generate-icon-variants.py makes. The splash in index.html
 * names them again. */
export const APP_ICONS = {
  amber: "/icons/icon-192.png",
  light: "/icons/icon-light-192.png",
  dark: "/icons/icon-dark-192.png",
} as const;
export type AppIcon = keyof typeof APP_ICONS;

/**
 * How the chat lays out its messages (GEL-240). `cozy`: the avatar, with the
 * name and the time above the text. `compact`: the time, the name and the
 * text on one line, without avatars.
 */
export const MESSAGE_DISPLAYS = ["cozy", "compact"] as const;
export type MessageDisplay = (typeof MESSAGE_DISPLAYS)[number];

/** The sizes of the messages' text, smallest first (GEL-240). They multiply
 * with the interface's text size. */
export const MESSAGE_SCALES = [
  { key: "87.5", factor: 0.875 },
  { key: "100", factor: 1 },
  { key: "112.5", factor: 1.125 },
  { key: "125", factor: 1.25 },
] as const;
export type MessageScale = (typeof MESSAGE_SCALES)[number]["key"];

export function messageScaleFactor(scale: MessageScale): number {
  return MESSAGE_SCALES.find((step) => step.key === scale)?.factor ?? 1;
}

/** How tight the server rail, the channel list and the member list are drawn
 * (GEL-236), tightest first. `compact` tightens the voice channel view too. */
export const DENSITIES = ["compact", "comfortable", "spacious"] as const;
export type Density = (typeof DENSITIES)[number];

type Preferences = {
  /** The logo on the start screen and the sign-in pages (GEL-214). */
  appIcon: AppIcon;
  /** What a double tap on a message reacts with (GEL-100). */
  defaultReaction: string;
  density: Density;
  /** The DM list shows the start of each conversation's last message
   *  (GEL-279). */
  dmPreview: boolean;
  /** ":)" and its like are sent as emoji (GEL-344). */
  emoticons: boolean;
  /** Pictures and videos shine no brighter than the page (GEL-255). */
  hdrLimit: boolean;
  messageDisplay: MessageDisplay;
  messageScale: MessageScale;
  motion: MotionChoice;
  /** The channel list names everyone in a busy voice channel too (GEL-165). */
  participantNames: boolean;
  /** How much of its colour the theme shows (GEL-248). */
  saturation: Saturation;
  spoilers: SpoilerChoice;
  uiScale: UiScale;
  /** Pictures from the photo picker and the camera are made smaller before
   *  they are sent (GEL-345). */
  uploadSaver: boolean;
};
const defaults: Preferences = {
  appIcon: "amber",
  defaultReaction: "👍",
  density: "comfortable",
  dmPreview: true,
  emoticons: false,
  hdrLimit: false,
  messageDisplay: "cozy",
  messageScale: "100",
  motion: "system",
  participantNames: false,
  saturation: "100",
  spoilers: "click",
  uiScale: "compact",
  uploadSaver: false,
};

export function isUiScale(value: unknown): value is UiScale {
  return UI_SCALES.some((step) => step.key === value);
}

export function isAppIcon(value: unknown): value is AppIcon {
  return typeof value === "string" && Object.hasOwn(APP_ICONS, value);
}

export function isMessageDisplay(value: unknown): value is MessageDisplay {
  return MESSAGE_DISPLAYS.some((display) => display === value);
}

export function isMessageScale(value: unknown): value is MessageScale {
  return MESSAGE_SCALES.some((step) => step.key === value);
}

export function isMotionChoice(value: unknown): value is MotionChoice {
  return MOTION_CHOICES.some((choice) => choice === value);
}

/** The stored choice. Up to v0.30 it was the switch `reducedMotion`, which
 * the inline script in index.html reads the same way. */
function savedMotion(saved: object): MotionChoice {
  if ("motion" in saved)
    return isMotionChoice(saved.motion) ? saved.motion : defaults.motion;
  return "reducedMotion" in saved && saved.reducedMotion === true
    ? "reduce"
    : defaults.motion;
}

/** The stored choice. Up to v0.30 it was the switch `compactRooms`, for the
 * voice channel view only. */
function savedDensity(saved: object): Density {
  if ("density" in saved)
    return DENSITIES.find((step) => step === saved.density) ?? defaults.density;
  return "compactRooms" in saved && saved.compactRooms === true
    ? "compact"
    : defaults.density;
}

export function parsePreferences(saved: unknown): Preferences {
  if (!saved || typeof saved !== "object") return defaults;
  return {
    appIcon:
      "appIcon" in saved && isAppIcon(saved.appIcon)
        ? saved.appIcon
        : defaults.appIcon,
    defaultReaction:
      "defaultReaction" in saved &&
      typeof saved.defaultReaction === "string" &&
      saved.defaultReaction
        ? saved.defaultReaction
        : defaults.defaultReaction,
    density: savedDensity(saved),
    dmPreview: !("dmPreview" in saved && saved.dmPreview === false),
    emoticons: "emoticons" in saved && saved.emoticons === true,
    hdrLimit: "hdrLimit" in saved && saved.hdrLimit === true,
    messageDisplay:
      "messageDisplay" in saved && isMessageDisplay(saved.messageDisplay)
        ? saved.messageDisplay
        : defaults.messageDisplay,
    messageScale:
      "messageScale" in saved && isMessageScale(saved.messageScale)
        ? saved.messageScale
        : defaults.messageScale,
    motion: savedMotion(saved),
    participantNames:
      "participantNames" in saved && saved.participantNames === true,
    saturation:
      "saturation" in saved && isSaturation(saved.saturation)
        ? saved.saturation
        : defaults.saturation,
    spoilers:
      ("spoilers" in saved &&
        SPOILER_CHOICES.find((choice) => choice === saved.spoilers)) ||
      defaults.spoilers,
    uiScale:
      "uiScale" in saved && isUiScale(saved.uiScale)
        ? saved.uiScale
        : defaults.uiScale,
    uploadSaver: "uploadSaver" in saved && saved.uploadSaver === true,
  };
}

function load(): Preferences {
  try {
    return parsePreferences(
      JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "null"),
    );
  } catch {
    return defaults;
  }
}

export const useInterfacePreferences = create<
  Preferences & { patch: (next: Partial<Preferences>) => void }
>((set) => ({
  ...load(),
  patch: (next) =>
    set((current) => {
      const value = {
        appIcon: next.appIcon ?? current.appIcon,
        defaultReaction: next.defaultReaction ?? current.defaultReaction,
        density: next.density ?? current.density,
        dmPreview: next.dmPreview ?? current.dmPreview,
        emoticons: next.emoticons ?? current.emoticons,
        hdrLimit: next.hdrLimit ?? current.hdrLimit,
        messageDisplay: next.messageDisplay ?? current.messageDisplay,
        messageScale: next.messageScale ?? current.messageScale,
        motion: next.motion ?? current.motion,
        participantNames: next.participantNames ?? current.participantNames,
        saturation: next.saturation ?? current.saturation,
        spoilers: next.spoilers ?? current.spoilers,
        uiScale: next.uiScale ?? current.uiScale,
        uploadSaver: next.uploadSaver ?? current.uploadSaver,
      };
      try {
        localStorage.setItem(STORAGE_KEY, JSON.stringify(value));
      } catch {
        /* Keep the controls usable when storage is disabled. */
      }
      return value;
    }),
}));
