// What the quick switcher finds of the settings (GEL-200): every area and the
// sections and settings people look for. Each is found by its name and by the
// keywords of both languages; the name shows in the interface's. The desktop
// app has the same list (desktop/ui/src/screens/settings/search.rs).

import { translate, type Catalog } from "../i18n/catalog.ts";
import { account } from "../i18n/catalogs/account.ts";
import { language } from "../i18n/catalogs/language.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { settingsSearch } from "../i18n/catalogs/settingsSearch.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import {
  visibleSettingsAreas,
  type SettingsArea,
  type SettingsSection,
} from "./settingsAreas.ts";

type Key<C> = C extends Catalog<infer De> ? keyof De & string : never;
type Keywords = Key<typeof settingsSearch>;

/** A name in both languages, for the one not shown. */
const named =
  <C extends Catalog>(catalog: C, key: Key<C>) =>
  () => ({
    label: translate(catalog as Catalog, key),
    names: [catalog.de[key], catalog.en[key]] as string[],
  });

type Section = {
  area: SettingsArea;
  section: SettingsSection;
  name: ReturnType<typeof named>;
  /** Also what tells it apart from the others. */
  keywords: Exclude<Keywords, SettingsArea>;
};

const SECTIONS: readonly Section[] = [
  {
    area: "security",
    section: "password",
    name: named(settings, "security.signIn.password"),
    keywords: "security.password",
  },
  {
    area: "security",
    section: "passkeys",
    name: named(settings, "security.passkeys"),
    keywords: "security.passkeys",
  },
  {
    area: "security",
    section: "two-factor",
    name: named(settings, "security.twoFactor"),
    keywords: "security.twoFactor",
  },
  {
    area: "security",
    section: "devices",
    name: named(account, "devices.title"),
    keywords: "security.devices",
  },
  {
    area: "security",
    section: "delete-account",
    name: named(account, "delete.title"),
    keywords: "security.deleteAccount",
  },
  {
    area: "appearance",
    section: "language",
    name: named(language, "section.title"),
    keywords: "appearance.language",
  },
  {
    area: "appearance",
    section: "color-scheme",
    name: named(settings, "appearance.colorScheme"),
    keywords: "appearance.colorScheme",
  },
  {
    area: "appearance",
    section: "view",
    name: named(settings, "appearance.view"),
    keywords: "appearance.view",
  },
  {
    area: "appearance",
    section: "messages",
    name: named(settings, "appearance.messages"),
    keywords: "appearance.messages",
  },
  {
    area: "audio",
    section: "input",
    name: named(voiceSettings, "input.microphone"),
    keywords: "audio.input",
  },
  {
    area: "audio",
    section: "input",
    name: named(voiceSettings, "ptt.ptt"),
    keywords: "audio.pushToTalk",
  },
  {
    area: "audio",
    section: "output",
    name: named(voiceSettings, "output.title"),
    keywords: "audio.output",
  },
  {
    area: "audio",
    section: "voice-processing",
    name: named(voiceSettings, "advanced.title"),
    keywords: "audio.voiceProcessing",
  },
  {
    area: "audio",
    section: "diagnostics",
    name: named(voiceSettings, "diagnostics.title"),
    keywords: "audio.diagnostics",
  },
  {
    area: "video",
    section: "camera",
    name: named(voiceSettings, "camera.title"),
    keywords: "video.camera",
  },
  {
    area: "video",
    section: "live",
    name: named(voiceSettings, "live.title"),
    keywords: "video.live",
  },
  {
    area: "notifications",
    section: "messages",
    name: named(notifications, "alerts.title"),
    keywords: "notifications.messages",
  },
  {
    area: "notifications",
    section: "reactions",
    name: named(notifications, "reactions.title"),
    keywords: "notifications.reactions",
  },
  {
    area: "notifications",
    section: "live",
    name: named(notifications, "live.title"),
    keywords: "notifications.live",
  },
  {
    area: "notifications",
    section: "servers",
    name: named(notifications, "servers.title"),
    keywords: "notifications.servers",
  },
  {
    area: "notifications",
    section: "lock-screen",
    name: named(notifications, "privacy.title"),
    keywords: "notifications.lockScreen",
  },
  {
    area: "privacy",
    section: "requests",
    name: named(settings, "privacy.requests.title"),
    keywords: "privacy.requests",
  },
  {
    area: "privacy",
    section: "saved-conversations",
    name: named(settings, "privacy.saved.title"),
    keywords: "privacy.savedConversations",
  },
  {
    area: "privacy",
    section: "trusted-domains",
    name: named(settings, "privacy.trusted.title"),
    keywords: "privacy.trustedDomains",
  },
];

/** An area, or one of its sections. */
export type SettingsPlace = { area: SettingsArea; section?: SettingsSection };

export type FoundSetting = {
  id: Keywords;
  place: SettingsPlace;
  label: string;
  /** "Einstellungen", and the area of a section. */
  detail: string;
  /** The names and keywords of both languages, separated by commas. */
  keywords: string;
};

const wordsOf = (names: readonly string[], key: Keywords) =>
  [...names, settingsSearch.de[key], settingsSearch.en[key]].join(", ");

/** The areas the navigation lists, each followed by its sections. */
export function settingsFound(feedback: boolean): FoundSetting[] {
  return visibleSettingsAreas(feedback).flatMap(({ id: area }) => {
    const { label, names } = named(settings, `area.${area}.label`)();
    return [
      {
        id: area,
        place: { area },
        label,
        detail: translate(settings, "title"),
        keywords: wordsOf(names, area),
      },
      ...SECTIONS.filter((section) => section.area === area).map(
        ({ section, name, keywords }) => {
          const { label: title, names } = name();
          return {
            id: keywords,
            place: { area, section },
            label: title,
            detail: translate(settingsSearch, "detail", { area: label }),
            keywords: wordsOf(names, keywords),
          };
        },
      ),
    ];
  });
}
