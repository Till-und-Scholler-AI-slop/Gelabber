// What the search over the settings and the quick switcher find (GEL-200):
// every page, every section and every setting. Each is found by its name and
// by the keywords of both languages; the name shows in the interface's. The
// desktop app has the same list (desktop/ui/src/screens/settings/search.rs).
//
// A setting's key is what its row or heading has as `data-setting`, and what
// an address such as `/settings/media#output` names.

import { translate, type Catalog } from "../i18n/catalog.ts";
import { account } from "../i18n/catalogs/account.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { language } from "../i18n/catalogs/language.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { pwa } from "../i18n/catalogs/pwa.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { settingsSearch } from "../i18n/catalogs/settingsSearch.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { settingsAreas, type SettingsArea } from "./settingsAreas.ts";

type Key<C> = C extends Catalog<infer De> ? keyof De & string : never;

/** A name in both languages, for the one not shown. */
const named =
  <C extends Catalog>(catalog: C, key: Key<C>) =>
  () => ({
    label: translate(catalog as Catalog, key),
    names: [catalog.de[key], catalog.en[key]] as string[],
  });

type Name = ReturnType<typeof named>;

/** The settings of each page, in its order. */
const SETTINGS: Partial<
  Record<SettingsArea, readonly (readonly [key: string, name: Name])[]>
> = {
  profile: [
    ["picture", named(settings, "profile.picture")],
    ["banner", named(settings, "card.banner")],
    ["name", named(settings, "profile.name")],
    ["pronouns", named(settings, "card.pronouns")],
    ["status", named(settings, "card.status")],
    ["bio", named(settings, "card.bio")],
    ["username", named(auth, "fieldLabel.username")],
    ["look", named(settings, "card.look")],
    ["decoration", named(settings, "card.decoration")],
    ["frame", named(settings, "card.frame")],
    ["effect", named(settings, "card.effect")],
    ["banner-color", named(settings, "card.bannerColor")],
    ["accent", named(settings, "card.accentColor")],
    ["tint", named(settings, "card.tint")],
    ["font", named(settings, "card.nameFont")],
    ["name-color", named(settings, "card.nameColor")],
    ["tag", named(settings, "profile.tag.title")],
  ],
  security: [
    ["email", named(settings, "security.email.label")],
    ["password", named(settings, "security.signIn.password")],
    ["passkeys", named(settings, "security.passkeys")],
    ["two-factor", named(settings, "security.twoFactor")],
    ["uploads", named(settings, "uploadQuota.title")],
    ["export", named(account, "export.title")],
    ["deactivate", named(account, "deactivate.title")],
    ["delete-account", named(account, "delete.title")],
  ],
  devices: [["approve", named(account, "approve.row")]],
  privacy: [
    ["requests", named(settings, "privacy.requests.title")],
    ["message-requests", named(settings, "privacy.requests.messages")],
    ["friend-requests", named(settings, "privacy.requests.friends")],
    ["card-friends-only", named(settings, "privacy.card.friendsOnly")],
    ["blocked", named(settings, "privacy.blocked.title")],
    ["trusted-domains", named(settings, "privacy.trusted.title")],
    ["lock-screen", named(notifications, "privacy.hideContent")],
    ["saved-conversations", named(settings, "privacy.saved.switch")],
  ],
  notifications: [
    ["system", named(notifications, "alerts.system")],
    ["push", named(notifications, "push.device")],
    ["sound", named(notifications, "alerts.sound")],
    ["reactions", named(notifications, "reactions.title")],
    ["live-notices", named(notifications, "live.notices")],
    ["popup", named(notifications, "alerts.toasts")],
    ["voice-chat", named(notifications, "alerts.voiceChat")],
    ["open-sound", named(notifications, "alerts.openSound")],
    ["unread-dot", named(notifications, "alerts.unreadDot")],
    ["servers", named(notifications, "servers.title")],
    ["away", named(settings, "presence.title")],
  ],
  sounds: [
    ["call-sounds", named(voiceSettings, "output.callSounds")],
    ["volume", named(voiceSettings, "output.callSoundVolume")],
  ],
  media: [
    ["input", named(voiceSettings, "input.microphone")],
    ["output", named(voiceSettings, "output.speaker")],
    ["camera", named(voiceSettings, "camera.title")],
    ["voice-input", named(voiceSettings, "ptt.send")],
    ["push-to-talk", named(voiceSettings, "ptt.ptt")],
    ["sensitivity", named(voiceSettings, "gate.title")],
    ["noise-filter", named(voiceSettings, "input.filter")],
    ["input-gain", named(voiceSettings, "input.gain")],
    ["call-volume", named(voiceSettings, "output.calls")],
    ["live-volume", named(voiceSettings, "output.liveSound")],
    ["ducking", named(voiceSettings, "output.ducking")],
    ["spatial", named(voiceSettings, "output.spatial")],
    ["background", named(voiceSettings, "camera.background")],
    ["camera-preview", named(voiceSettings, "camera.askFirst")],
    ["live", named(voiceSettings, "live.title")],
    ["auto-watch", named(voiceSettings, "live.autoWatch")],
    ["live-float", named(voiceSettings, "output.liveFloat")],
    ["live-preview", named(voiceSettings, "live.preview")],
    ["keep-sharp", named(voiceSettings, "live.weak")],
    ["share-sound", named(voiceSettings, "live.shareSound")],
    ["video-quality", named(voiceSettings, "quality.title")],
    ["camera-quality", named(voiceSettings, "quality.camera")],
    ["live-quality", named(voiceSettings, "quality.live")],
    ["economy", named(voiceSettings, "upload.economy")],
    ["video-limit", named(voiceSettings, "upload.videoLimit")],
    ["voice-processing", named(voiceSettings, "advanced.title")],
    ["echo", named(voiceSettings, "advanced.echo")],
    ["even-volume", named(voiceSettings, "advanced.autoGain")],
    ["troubleshooting", named(voiceSettings, "trouble.title")],
    ["picture-stats", named(voiceSettings, "trouble.pictureStats")],
    ["software-video", named(voiceSettings, "trouble.software")],
    ["codec", named(voiceSettings, "trouble.codec")],
    ["browser-filter", named(voiceSettings, "mode.browser")],
    ["reset", named(voiceSettings, "trouble.reset")],
  ],
  appearance: [
    ["color-scheme", named(settings, "appearance.colorScheme")],
    ["text-size", named(settings, "appearance.textSize")],
    ["message-scale", named(settings, "appearance.messageScale")],
    ["message-display", named(settings, "appearance.messageDisplay")],
    ["motion", named(settings, "appearance.reducedMotion")],
    ["density", named(settings, "appearance.density")],
    ["participant-names", named(settings, "appearance.participantNames")],
    ["dm-preview", named(settings, "appearance.dmPreview")],
    ["messages", named(settings, "appearance.messages")],
    ["gifs", named(settings, "appearance.autoplayGifs")],
    ["link-previews", named(settings, "appearance.linkPreviews")],
    ["reactions", named(settings, "appearance.showReactions")],
    ["default-reaction", named(settings, "chat.defaultReaction")],
    ["emoticons", named(settings, "chat.emoticons")],
    ["spoilers", named(settings, "chat.spoilers")],
    ["typing", named(settings, "chat.typingStyle")],
    ["appearance-advanced", named(settings, "appearance.advanced")],
    ["saturation", named(settings, "appearance.saturation")],
    ["hdr", named(settings, "appearance.hdrLimit")],
    ["upload-saver", named(settings, "appearance.uploadSaver")],
    ["device-theme", named(themes, "device.label")],
    ["server-accents", named(themes, "serverAccents.label")],
    ["app-icon", named(settings, "appearance.appIcon")],
  ],
  shortcuts: [["push-to-talk", named(voiceSettings, "ptt.ptt")]],
  app: [
    ["install", named(pwa, "install.label")],
    ["language", named(language, "choice")],
    ["time-format", named(language, "time.label")],
    ["support", named(settings, "app.support")],
    ["about", named(settings, "app.about")],
  ],
};

/** A page, or one of its settings. */
export type SettingsPlace = { area: SettingsArea; section?: string };

export type FoundSetting = {
  id: string;
  place: SettingsPlace;
  label: string;
  /** "Einstellungen", and the page of a setting. */
  detail: string;
  /** The names and keywords of both languages, separated by commas. */
  keywords: string;
};

const wordsOf = (names: readonly string[], id: string) => {
  // The catalog's keys have no hyphens.
  const key = id.replace(/-([a-z])/g, (_, letter: string) =>
    letter.toUpperCase(),
  );
  const more = ({ de, en }: { de: object; en: object }) =>
    [de, en].flatMap((words) => (words as Record<string, string>)[key] ?? []);
  return [...names, ...more(settingsSearch)].join(", ");
};

/** The pages there are, each followed by its settings. */
export function settingsFound(feedback: boolean): FoundSetting[] {
  return settingsAreas(feedback).flatMap((area) => {
    const { label, names } = named(settings, `area.${area}.label`)();
    return [
      {
        id: area,
        place: { area },
        label,
        detail: translate(settings, "title"),
        keywords: wordsOf(names, area),
      },
      ...(SETTINGS[area] ?? []).map(([section, name]) => {
        const { label: title, names } = name();
        const id = `${area}.${section}`;
        return {
          id,
          place: { area, section },
          label: title,
          detail: translate(settingsSearch, "detail", { area: label }),
          keywords: wordsOf(names, id),
        };
      }),
    ];
  });
}
