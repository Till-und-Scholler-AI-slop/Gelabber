import { create } from "zustand";

const STORAGE_KEY = "gelabber.interface";

/**
 * Text size. The keys are what is stored, so they keep their old names:
 * `compact` is the normal size and the default, the others enlarge it.
 */
export const UI_SCALES = {
  compact: 1,
  standard: 1.125,
  large: 1.25,
} as const;
export type UiScale = keyof typeof UI_SCALES;

/** When a spoiler shows without a click (GEL-112). `moderated`: on servers
 * where the person has `manage_messages`. */
export const SPOILER_CHOICES = ["click", "moderated", "always"] as const;
export type SpoilerChoice = (typeof SPOILER_CHOICES)[number];

type Preferences = {
  compactRooms: boolean;
  /** What a double tap on a message reacts with (GEL-100). */
  defaultReaction: string;
  /** ":)" and its like are sent as emoji (GEL-344). */
  emoticons: boolean;
  /** The channel list names everyone in a busy voice channel too (GEL-165). */
  participantNames: boolean;
  reducedMotion: boolean;
  spoilers: SpoilerChoice;
  uiScale: UiScale;
};
const defaults: Preferences = {
  compactRooms: false,
  defaultReaction: "👍",
  emoticons: false,
  participantNames: false,
  reducedMotion: false,
  spoilers: "click",
  uiScale: "compact",
};

export function isUiScale(value: unknown): value is UiScale {
  return typeof value === "string" && Object.hasOwn(UI_SCALES, value);
}

export function parsePreferences(saved: unknown): Preferences {
  if (!saved || typeof saved !== "object") return defaults;
  return {
    compactRooms: "compactRooms" in saved && saved.compactRooms === true,
    defaultReaction:
      "defaultReaction" in saved &&
      typeof saved.defaultReaction === "string" &&
      saved.defaultReaction
        ? saved.defaultReaction
        : defaults.defaultReaction,
    emoticons: "emoticons" in saved && saved.emoticons === true,
    participantNames:
      "participantNames" in saved && saved.participantNames === true,
    reducedMotion: "reducedMotion" in saved && saved.reducedMotion === true,
    spoilers:
      ("spoilers" in saved &&
        SPOILER_CHOICES.find((choice) => choice === saved.spoilers)) ||
      defaults.spoilers,
    uiScale:
      "uiScale" in saved && isUiScale(saved.uiScale)
        ? saved.uiScale
        : defaults.uiScale,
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
        compactRooms: next.compactRooms ?? current.compactRooms,
        defaultReaction: next.defaultReaction ?? current.defaultReaction,
        emoticons: next.emoticons ?? current.emoticons,
        participantNames: next.participantNames ?? current.participantNames,
        reducedMotion: next.reducedMotion ?? current.reducedMotion,
        spoilers: next.spoilers ?? current.spoilers,
        uiScale: next.uiScale ?? current.uiScale,
      };
      try {
        localStorage.setItem(STORAGE_KEY, JSON.stringify(value));
      } catch {
        /* Keep the controls usable when storage is disabled. */
      }
      return value;
    }),
}));
