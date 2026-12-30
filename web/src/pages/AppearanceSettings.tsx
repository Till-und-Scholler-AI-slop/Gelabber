// Settings › Darstellung (GEL-919): an excerpt of the app on top, the colour
// scheme with a few themes, then reading, the lists and the messages; what is
// rarely changed folds.

import { useEffect, useState } from "react";

import { useSession } from "../auth/session.ts";
import { Modal } from "../components/Modal.tsx";
import { EmojiPickerLoader } from "../components/ReactionBar.tsx";
import {
  PageRow,
  SelectRow,
  SettingRow,
  SettingsFold,
  SettingsGroup,
  StripRow,
  SwitchRow,
} from "../components/SettingsRows.tsx";
import { TypingDots } from "../components/TypingDots.tsx";
import { Button } from "../components/ui/Button.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { Select } from "../components/ui/Select.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useMediaQuery } from "../components/useMediaQuery.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { themes as themeTexts } from "../i18n/catalogs/themes.ts";
import { useDrawnScale } from "../interface/drawnScale.ts";
import {
  APP_ICONS,
  DENSITIES,
  MESSAGE_DISPLAYS,
  MESSAGE_SCALES,
  MOTION_CHOICES,
  SPOILER_CHOICES,
  UI_SCALES,
  useInterfacePreferences,
  type AppIcon,
  type MessageScale,
  type UiScale,
} from "../interface/preferences.ts";
import {
  changeDisplaySettings,
  useDisplaySettings,
  type DisplaySettings,
} from "../messages/displaySettings.ts";
import {
  useChangeTypingStyle,
  useTypingStyle,
} from "../messages/typingStyle.ts";
import {
  changeTheme,
  retryThemes,
  syncThemes,
  themesBusy,
} from "../theme/account.ts";
import { themesOf, useThemeChoice } from "../theme/choice.ts";
import { setDeviceTheme } from "../theme/device.ts";
import {
  SATURATIONS,
  type Saturation,
  type ThemeDefinition,
  type ThemeMode,
} from "../theme/model.ts";
import { ThemePreview } from "../theme/ThemePreview.tsx";
import { ThemeTiles } from "../theme/ThemeTiles.tsx";
import { formatTyping, TYPING_STYLES } from "../ws/live.ts";

/** Each text size's name in the catalog; the stored keys start with digits. */
const SCALE_LABELS = {
  "75": "appearance.scale.size75",
  "90": "appearance.scale.size90",
  compact: "appearance.scale.compact",
  standard: "appearance.scale.standard",
  large: "appearance.scale.large",
  "150": "appearance.scale.size150",
  "175": "appearance.scale.size175",
  "200": "appearance.scale.size200",
} as const satisfies Record<UiScale, string>;

const ICON_LABELS = {
  amber: "appearance.appIcon.amber",
  light: "appearance.appIcon.light",
  dark: "appearance.appIcon.dark",
} as const satisfies Record<AppIcon, string>;

const MESSAGE_SCALE_LABELS = {
  "87.5": "appearance.scale.size87",
  "100": SCALE_LABELS.compact,
  "112.5": SCALE_LABELS.standard,
  "125": SCALE_LABELS.large,
} as const satisfies Record<MessageScale, string>;

/** Themes of a mode shown here; "Alle Themes" has the others. */
const FEW = 6;

/** Saved for the account: says so, or that it was not. */
function useSaved() {
  const { status, show } = useInlineStatus();
  return {
    status,
    after: async (change: Promise<boolean>) => {
      const saved = await change;
      show({
        tone: saved ? "success" : "error",
        message: translate(common, saved ? "saved" : "notSaved"),
      });
    },
  };
}

export function AppearanceSettings() {
  return (
    <>
      <ThemeSettings />
      <ReadingSettings />
      <ListSettings />
      <MessageSettings />
      <div className="setting-group">
        <AdvancedAppearance />
      </div>
    </>
  );
}

function ThemeSettings() {
  const t = useT(settings);
  const tt = useT(themeTexts);
  const tc = useT(common);
  const choice = useThemeChoice();
  const { state, theme, followsDevice, chosen } = choice;
  const [pointed, setPointed] = useState<ThemeDefinition | null>(null);
  const saved = useSaved();
  const unavailable =
    state.status === "loading" ||
    state.status === "error" ||
    state.status === "conflict";
  const busy = themesBusy(state);
  useEffect(() => {
    void syncThemes();
  }, []);
  const few = (mode: ThemeMode) => {
    const all = themesOf(state.doc, mode);
    const at = all.findIndex(({ id }) => chosen(id));
    // The one in use is always among them.
    return at < FEW ? all.slice(0, FEW) : [...all.slice(0, FEW - 1), all[at]!];
  };
  const modes: ThemeMode[] = followsDevice ? ["light", "dark"] : [theme.mode];
  return (
    <SettingsGroup>
      <ThemePreview theme={pointed ?? theme} />
      <StripRow<ThemeMode | "system">
        setting="color-scheme"
        label={t("appearance.colorScheme")}
        options={(["light", "dark", "system"] as const).map((value) => ({
          value,
          label: t(`appearance.mode.${value}`),
          disabled: unavailable,
        }))}
        value={followsDevice ? "system" : theme.mode}
        onChange={(mode) => {
          if (!busy) void saved.after(choice.follow(mode));
        }}
      />
      {modes.map((mode) => (
        <div key={mode} className="theme-few">
          {followsDevice ? <h4>{tt(`mode.${mode}`)}</h4> : null}
          <ThemeTiles
            label={tt(`mode.${mode}`)}
            themes={few(mode)}
            chosen={chosen}
            disabled={unavailable || busy}
            onTake={(next) => void saved.after(choice.take(next))}
            onPoint={setPointed}
          />
        </div>
      ))}
      {unavailable && state.error ? (
        <div className="setting-actions">
          <p className="ui-field-error">{state.error}</p>
          <Button size="sm" onClick={() => void retryThemes()}>
            {state.pending ? t("appearance.retryApply") : tc("tryAgain")}
          </Button>
        </div>
      ) : null}
      <InlineStatus status={saved.status} />
      <PageRow area="themes" label={t("appearance.moreThemes")} />
    </SettingsGroup>
  );
}

function ReadingSettings() {
  const t = useT(settings);
  const preferences = useInterfacePreferences();
  const drawnScale = useDrawnScale();
  return (
    <SettingsGroup title={t("appearance.reading")}>
      <SelectRow<UiScale>
        id="text-size"
        setting="text-size"
        label={t("appearance.textSize")}
        hint={
          drawnScale === preferences.uiScale
            ? null
            : t("appearance.scaleNarrow", {
                chosen: t(SCALE_LABELS[preferences.uiScale]),
                drawn: t(SCALE_LABELS[drawnScale]),
              })
        }
        options={UI_SCALES.map(({ key }) => ({
          value: key,
          label: t(SCALE_LABELS[key]),
        }))}
        value={preferences.uiScale}
        onChange={(uiScale) => preferences.patch({ uiScale })}
      />
      <SelectRow<MessageScale>
        id="message-text-size"
        setting="message-scale"
        label={t("appearance.messageScale")}
        options={MESSAGE_SCALES.map(({ key }) => ({
          value: key,
          label: t(MESSAGE_SCALE_LABELS[key]),
        }))}
        value={preferences.messageScale}
        onChange={(messageScale) => preferences.patch({ messageScale })}
      />
      <StripRow
        setting="message-display"
        label={t("appearance.messageDisplay")}
        options={MESSAGE_DISPLAYS.map((value) => ({
          value,
          label: t(`appearance.messageDisplay.${value}`),
        }))}
        value={preferences.messageDisplay}
        onChange={(messageDisplay) => preferences.patch({ messageDisplay })}
      />
      <StripRow
        setting="motion"
        label={t("appearance.reducedMotion")}
        options={MOTION_CHOICES.map((value) => ({
          value,
          label: t(`appearance.motion.${value}`),
        }))}
        value={preferences.motion}
        onChange={(motion) => preferences.patch({ motion })}
      />
    </SettingsGroup>
  );
}

function ListSettings() {
  const t = useT(settings);
  const preferences = useInterfacePreferences();
  return (
    <SettingsGroup title={t("appearance.lists")}>
      <StripRow
        setting="density"
        label={t("appearance.density")}
        options={DENSITIES.map((value) => ({
          value,
          label: t(`appearance.density.${value}`),
        }))}
        value={preferences.density}
        onChange={(density) => preferences.patch({ density })}
      />
      <SwitchRow
        setting="participant-names"
        label={t("appearance.participantNames")}
        checked={preferences.participantNames}
        onChange={(participantNames) => preferences.patch({ participantNames })}
      />
      <SwitchRow
        setting="dm-preview"
        label={t("appearance.dmPreview")}
        checked={preferences.dmPreview}
        onChange={(dmPreview) => preferences.patch({ dmPreview })}
      />
    </SettingsGroup>
  );
}

const MESSAGE_SWITCHES = [
  ["autoplay_gifs", "gifs", "appearance.autoplayGifs"],
  ["link_previews", "link-previews", "appearance.linkPreviews"],
  ["reactions", "reactions", "appearance.showReactions"],
] as const satisfies readonly (readonly [
  keyof DisplaySettings,
  string,
  string,
])[];

/** What messages show and what happens while one is written. The first three
 * and the typing indicator are the account's (GEL-244, GEL-81), the others
 * this device's. */
function MessageSettings() {
  const t = useT(settings);
  const shown = useDisplaySettings();
  const preferences = useInterfacePreferences();
  const saved = useSaved();
  const touch = useMediaQuery("(any-pointer: coarse)");
  return (
    <SettingsGroup setting="messages" title={t("appearance.messages")}>
      {/* Left out while they are not known. */}
      {shown.known
        ? MESSAGE_SWITCHES.map(([key, setting, label]) => (
            <SwitchRow
              key={key}
              setting={setting}
              label={t(label)}
              hint={
                key === "autoplay_gifs"
                  ? t("appearance.autoplayGifsHint")
                  : null
              }
              checked={shown[key]}
              onChange={(on) =>
                void saved.after(changeDisplaySettings({ [key]: on }))
              }
            />
          ))
        : null}
      <InlineStatus status={saved.status} />
      {touch ? <DefaultReactionRow /> : null}
      <SwitchRow
        setting="emoticons"
        label={t("chat.emoticons")}
        checked={preferences.emoticons}
        onChange={(emoticons) => preferences.patch({ emoticons })}
      />
      <SelectRow
        setting="spoilers"
        label={t("chat.spoilers")}
        options={SPOILER_CHOICES.map((value) => ({
          value,
          label: t(`chat.spoilers.${value}`),
        }))}
        value={preferences.spoilers}
        onChange={(spoilers) => preferences.patch({ spoilers })}
      />
      <TypingStyleRow />
    </SettingsGroup>
  );
}

/** The emoji a double tap on a message reacts with (GEL-100). */
function DefaultReactionRow() {
  const t = useT(settings);
  const { defaultReaction, patch } = useInterfacePreferences();
  const [picking, setPicking] = useState(false);
  return (
    <SettingRow
      setting="default-reaction"
      label={t("chat.defaultReaction")}
      hint={t("chat.defaultReactionHint")}
    >
      <button
        type="button"
        className="settings-default-reaction"
        aria-haspopup="dialog"
        aria-label={t("chat.defaultReactionLabel", { emoji: defaultReaction })}
        onClick={() => setPicking(true)}
      >
        <span aria-hidden="true">{defaultReaction}</span>
      </button>
      <Modal
        open={picking}
        onClose={() => setPicking(false)}
        title={t("chat.defaultReaction")}
        wide
      >
        {picking ? (
          <EmojiPickerLoader
            marked={new Set([defaultReaction])}
            onSelect={(emoji) => {
              patch({ defaultReaction: emoji });
              setPicking(false);
            }}
          />
        ) : null}
      </Modal>
    </SettingRow>
  );
}

/** "My typing indicator" (GEL-81): the style others see while only this
 * account types, with the line they see under its name. */
function TypingStyleRow() {
  const t = useT(settings);
  const name = useSession((state) => state.user?.name ?? "");
  const { data } = useTypingStyle();
  const change = useChangeTypingStyle();
  const saved = useSaved();
  const shown = change.isPending ? change.variables : data?.style;
  return (
    <>
      <StripRow
        setting="typing"
        label={t("chat.typingStyle")}
        hint={
          <span className="settings-typing-preview" aria-hidden="true">
            <TypingDots style={shown ?? "dots"} />
            <span className="truncate">{formatTyping([name])}</span>
          </span>
        }
        options={TYPING_STYLES.map((value) => ({
          value,
          label: t(`chat.typingStyle.${value}`),
          disabled: !data,
        }))}
        value={shown ?? null}
        onChange={(style) =>
          void saved.after(
            change.mutateAsync(style).then(
              () => true,
              () => false,
            ),
          )
        }
      />
      <InlineStatus status={saved.status} />
    </>
  );
}

function AdvancedAppearance() {
  const t = useT(settings);
  const tt = useT(themeTexts);
  const preferences = useInterfacePreferences();
  const { state, own, active } = useThemeChoice();
  const saved = useSaved();
  const touch = useMediaQuery("(any-pointer: coarse)");
  return (
    <SettingsFold
      setting="appearance-advanced"
      title={t("appearance.advanced")}
    >
      <SelectRow<Saturation>
        id="saturation"
        setting="saturation"
        label={t("appearance.saturation")}
        options={SATURATIONS.map(({ key }) => ({
          value: key,
          label: t(`appearance.saturation.s${key}`),
        }))}
        value={preferences.saturation}
        onChange={(saturation) => preferences.patch({ saturation })}
      />
      <SettingRow
        setting="app-icon"
        label={t("appearance.appIcon")}
        htmlFor="app-icon"
      >
        <img
          src={APP_ICONS[preferences.appIcon]}
          alt=""
          width={28}
          height={28}
        />
        <Select
          id="app-icon"
          value={preferences.appIcon}
          onChange={(event) =>
            preferences.patch({ appIcon: event.target.value as AppIcon })
          }
        >
          {Object.entries(ICON_LABELS).map(([icon, label]) => (
            <option key={icon} value={icon}>
              {t(label)}
            </option>
          ))}
        </Select>
      </SettingRow>
      <SwitchRow
        setting="device-theme"
        label={tt("device.label")}
        checked={own !== null}
        onChange={(on) => setDeviceTheme(on ? active : null)}
      />
      <SwitchRow
        setting="server-accents"
        label={tt("serverAccents.label")}
        checked={state.doc.useServerAccents}
        disabled={themesBusy(state) && state.status !== "saving"}
        onChange={(on) => {
          if (state.status !== "saving")
            void saved.after(changeTheme({ kind: "serverAccents", on }));
        }}
      />
      <InlineStatus status={saved.status} />
      {touch ? (
        <SwitchRow
          setting="upload-saver"
          label={t("appearance.uploadSaver")}
          hint={t("appearance.uploadSaverHint")}
          checked={preferences.uploadSaver}
          onChange={(uploadSaver) => preferences.patch({ uploadSaver })}
        />
      ) : null}
      {canLimitHdr() ? (
        <SwitchRow
          setting="hdr"
          label={t("appearance.hdrLimit")}
          checked={preferences.hdrLimit}
          onChange={(hdrLimit) => preferences.patch({ hdrLimit })}
        />
      ) : null}
    </SettingsFold>
  );
}

/** Elsewhere the switch would do nothing. */
function canLimitHdr(): boolean {
  return (
    typeof CSS !== "undefined" &&
    CSS.supports("dynamic-range-limit", "standard")
  );
}
