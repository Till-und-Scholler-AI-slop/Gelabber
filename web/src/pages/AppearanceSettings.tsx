import { Link } from "@tanstack/react-router";
import { useEffect } from "react";

import { SettingsGroup } from "../components/SettingsGroup.tsx";
import { Button } from "../components/ui/Button.tsx";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { RadioCard } from "../components/ui/RadioCard.tsx";
import { Select } from "../components/ui/Select.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { changeAccountLocale, changeTimeFormat } from "../i18n/account.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { language } from "../i18n/catalogs/language.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { formatTime } from "../i18n/format.ts";
import {
  currentTimeFormat,
  isTimeFormat,
  LOCALES,
  TIME_FORMATS,
  useCurrentLocale,
} from "../i18n/locale.ts";
import { useDrawnScale } from "../interface/drawnScale.ts";
import {
  APP_ICONS,
  isAppIcon,
  DENSITIES,
  isMessageDisplay,
  isMessageScale,
  isMotionChoice,
  isUiScale,
  MESSAGE_DISPLAYS,
  MESSAGE_SCALES,
  MOTION_CHOICES,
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
import { accessibilityUrl } from "../public/urls.ts";
import { retryThemes, syncThemes, useAccountThemes } from "../theme/account.ts";
import { chooseTheme, ownThemeId, useDeviceTheme } from "../theme/device.ts";
import { endThemePreview } from "../theme/preview.ts";
import {
  fadeTheme,
  isSaturation,
  SATURATIONS,
  type ThemeDefinition,
} from "../theme/model.ts";
import {
  BUILTIN_THEMES,
  builtinTheme,
  systemThemes,
  themeName,
} from "../theme/presets.ts";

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

// Under Hell and Dunkel, the theme's name, which stays as it is.
const MODES = ["light", "dark", "system"] as const;

/** A small picture of the theme on its card: page, panel, text and accent. */
function ModeSwatch({ theme }: { theme: ThemeDefinition }) {
  const saturation = useInterfacePreferences((s) => s.saturation);
  const { colors } = fadeTheme(theme, saturation);
  return (
    <span
      className="settings-mode-swatch"
      style={{ background: colors.background, borderColor: colors.border }}
    >
      <i style={{ background: colors.panel }} />
      <b style={{ background: colors.text }} />
      <em style={{ background: colors.accent }} />
    </span>
  );
}

/** An afternoon, whose hour tells the two clocks apart. */
const EXAMPLE_TIME = new Date(2026, 0, 1, 14, 30);

/**
 * The account's language and time format. Each language is named in itself,
 * with its name in the interface's language below when that differs.
 */
function LanguageSettings() {
  const t = useT(language);
  const locale = useCurrentLocale();
  const status = useInlineStatus();
  const showSaved = (saved: boolean) =>
    status.show({
      tone: saved ? "success" : "error",
      message: translate(common, saved ? "saved" : "notSaved"),
    });
  return (
    <SettingsGroup
      section="language"
      title={t("section.title")}
      scope="account"
    >
      <div className="settings-language-options">
        {LOCALES.map((option) => {
          const label = t(`option.${option}`);
          const name = t(`name.${option}`);
          // Not disabled while a choice saves: a disabled radio would drop
          // the keyboard focus that just picked it.
          return (
            <RadioCard
              key={option}
              name="ui-language"
              label={label}
              description={name === label ? undefined : name}
              checked={locale === option}
              onChange={async () =>
                showSaved(await changeAccountLocale(option))
              }
            />
          );
        })}
      </div>
      <p className="settings-hint">{t("hint")}</p>
      <div className="settings-row settings-row--stacked">
        <label htmlFor="time-format" className="ui-choice-text">
          {t("time.label")}
          <small>{t("time.example", { time: formatTime(EXAMPLE_TIME) })}</small>
        </label>
        <Select
          id="time-format"
          value={currentTimeFormat()}
          onChange={async (event) => {
            const format = event.target.value;
            if (isTimeFormat(format)) showSaved(await changeTimeFormat(format));
          }}
        >
          {TIME_FORMATS.map((format) => (
            <option key={format} value={format}>
              {t(`time.${format}`)}
            </option>
          ))}
        </Select>
      </div>
      <InlineStatus status={status.status} />
    </SettingsGroup>
  );
}

const MESSAGE_SWITCHES = [
  ["autoplay_gifs", "appearance.autoplayGifs"],
  ["link_previews", "appearance.linkPreviews"],
  ["reactions", "appearance.showReactions"],
] as const satisfies readonly (readonly [keyof DisplaySettings, string])[];

/** What messages show, for the account on every device (GEL-244). A v0.31
 * server keeps none of it (remove in v0.33). */
function MessageSettings() {
  const t = useT(settings);
  const shown = useDisplaySettings();
  const status = useInlineStatus();
  if (!shown.supported) return null;
  return (
    <SettingsGroup
      section="messages"
      title={t("appearance.messages")}
      scope="account"
    >
      {MESSAGE_SWITCHES.map(([key, label]) => (
        <Switch
          key={key}
          className="settings-row"
          label={t(label)}
          description={t(`${label}Hint`)}
          checked={shown[key]}
          onChange={async (event) => {
            const saved = await changeDisplaySettings({
              [key]: event.target.checked,
            });
            status.show({
              tone: saved ? "success" : "error",
              message: translate(common, saved ? "saved" : "notSaved"),
            });
          }}
        />
      ))}
      <InlineStatus status={status.status} />
    </SettingsGroup>
  );
}

/** Elsewhere the switch would do nothing. */
function canLimitHdr(): boolean {
  return (
    typeof CSS !== "undefined" &&
    CSS.supports("dynamic-range-limit", "standard")
  );
}

/** Settings area "Darstellung": light or dark, text size, how messages are
 * laid out and their own text size, density, the DM list's message
 * preview, smaller uploads, colour saturation, HDR brightness, and what
 * messages show. */
export function AppearanceSettings() {
  const t = useT(settings);
  const tc = useT(common);
  const preferences = useInterfacePreferences();
  const locale = useCurrentLocale();
  const drawnScale = useDrawnScale();
  const themes = useAccountThemes();
  const status = useInlineStatus();
  // This device's own theme, chosen in Themes, else the account's.
  const own = ownThemeId(
    themes.doc,
    useDeviceTheme((s) => s.id),
  );
  const active = own ?? themes.doc.active;
  const system = systemThemes(themes.doc);
  // Not disabled while a choice saves: a disabled radio would drop the
  // keyboard focus that just picked it.
  const unavailable =
    themes.status === "loading" ||
    themes.status === "error" ||
    themes.status === "conflict";
  const saving = themes.status === "saving" || !!themes.pending;
  const otherTheme = MODES.some((mode) => mode === active)
    ? null
    : (themes.doc.customThemes.find((theme) => theme.id === active) ??
      BUILTIN_THEMES.find((theme) => theme.id === active));

  useEffect(() => {
    void syncThemes();
  }, []);

  return (
    <>
      <LanguageSettings />

      <SettingsGroup
        section="color-scheme"
        title={t("appearance.colorScheme")}
        scope={own === null ? "account" : "device"}
      >
        <div className="settings-mode-options">
          {MODES.map((mode) => (
            <label key={mode} className="settings-mode-option">
              <input
                type="radio"
                name="theme-mode"
                className="ui-check"
                checked={active === mode}
                disabled={unavailable}
                // Also on the theme in use, which is no change.
                onClick={() => {
                  if (!saving) endThemePreview();
                }}
                onChange={async () => {
                  if (saving) return;
                  status.show(
                    (await chooseTheme(mode, themes.doc))
                      ? { tone: "success", message: translate(common, "saved") }
                      : {
                          tone: "error",
                          message: translate(common, "notSaved"),
                        },
                  );
                }}
              />
              {mode === "system" ? (
                <span className="settings-mode-swatch settings-mode-swatch--split">
                  <ModeSwatch theme={system.light} />
                  <ModeSwatch theme={system.dark} />
                </span>
              ) : (
                <ModeSwatch theme={builtinTheme(mode)} />
              )}
              <span className="ui-choice-text">
                {t(`appearance.mode.${mode}`)}
                <small>
                  {mode === "system"
                    ? t("appearance.mode.systemHint")
                    : themeName(builtinTheme(mode))}
                </small>
              </span>
            </label>
          ))}
        </div>
        {unavailable && themes.error ? (
          <>
            <p className="ui-field-error">{themes.error}</p>
            <Button size="sm" onClick={() => void retryThemes()}>
              {themes.pending ? t("appearance.retryApply") : tc("tryAgain")}
            </Button>
          </>
        ) : null}
        <p className="settings-hint">
          {otherTheme
            ? `${t("appearance.activeTheme", { name: themeName(otherTheme) })} `
            : null}
          <Link
            to="/settings/$area"
            params={{ area: "themes" }}
            className="settings-link"
          >
            {t("appearance.moreThemes")}
          </Link>
        </p>
        <InlineStatus status={status.status} />
      </SettingsGroup>

      <SettingsGroup section="view" title={t("appearance.view")} scope="device">
        <div className="settings-row settings-row--stacked">
          <label htmlFor="text-size" className="ui-choice-text">
            {t("appearance.textSize")}
            <small>{t("appearance.textSizeHint")}</small>
          </label>
          <Select
            id="text-size"
            value={preferences.uiScale}
            aria-describedby={
              drawnScale === preferences.uiScale
                ? undefined
                : "text-size-narrow"
            }
            onChange={(event) => {
              const uiScale = event.target.value;
              if (isUiScale(uiScale)) preferences.patch({ uiScale });
            }}
          >
            {UI_SCALES.map(({ key }) => (
              <option key={key} value={key}>
                {t(SCALE_LABELS[key])}
              </option>
            ))}
          </Select>
          {drawnScale === preferences.uiScale ? null : (
            <p id="text-size-narrow" className="settings-hint">
              {t("appearance.scaleNarrow", {
                chosen: t(SCALE_LABELS[preferences.uiScale]),
                drawn: t(SCALE_LABELS[drawnScale]),
              })}
            </p>
          )}
        </div>
        <div className="settings-row settings-row--stacked">
          <label htmlFor="message-display" className="ui-choice-text">
            {t("appearance.messageDisplay")}
            <small>
              {t(`appearance.messageDisplay.${preferences.messageDisplay}Hint`)}
            </small>
          </label>
          <Select
            id="message-display"
            value={preferences.messageDisplay}
            onChange={(event) => {
              const messageDisplay = event.target.value;
              if (isMessageDisplay(messageDisplay))
                preferences.patch({ messageDisplay });
            }}
          >
            {MESSAGE_DISPLAYS.map((display) => (
              <option key={display} value={display}>
                {t(`appearance.messageDisplay.${display}`)}
              </option>
            ))}
          </Select>
        </div>
        <div className="settings-row settings-row--stacked">
          <label htmlFor="message-text-size" className="ui-choice-text">
            {t("appearance.messageScale")}
            <small>{t("appearance.messageScaleHint")}</small>
          </label>
          <Select
            id="message-text-size"
            value={preferences.messageScale}
            onChange={(event) => {
              const messageScale = event.target.value;
              if (isMessageScale(messageScale))
                preferences.patch({ messageScale });
            }}
          >
            {MESSAGE_SCALES.map(({ key }) => (
              <option key={key} value={key}>
                {t(MESSAGE_SCALE_LABELS[key])}
              </option>
            ))}
          </Select>
        </div>
        <div className="settings-row settings-row--stacked">
          <span className="ui-choice-text">
            {t("appearance.density")}
            <small>{t("appearance.densityHint")}</small>
          </span>
          <ChipGroup
            label={t("appearance.density")}
            options={DENSITIES.map((step) => ({
              value: step,
              label: t(`appearance.density.${step}`),
            }))}
            value={preferences.density}
            onChange={(density) => preferences.patch({ density })}
          />
        </div>
        <Switch
          className="settings-row"
          label={t("appearance.participantNames")}
          description={t("appearance.participantNamesHint")}
          checked={preferences.participantNames}
          onChange={(event) =>
            preferences.patch({ participantNames: event.target.checked })
          }
        />
        <Switch
          className="settings-row"
          label={t("appearance.dmPreview")}
          description={t("appearance.dmPreviewHint")}
          checked={preferences.dmPreview}
          onChange={(event) =>
            preferences.patch({ dmPreview: event.target.checked })
          }
        />
        <Switch
          className="settings-row"
          label={t("appearance.uploadSaver")}
          description={t("appearance.uploadSaverHint")}
          checked={preferences.uploadSaver}
          onChange={(event) =>
            preferences.patch({ uploadSaver: event.target.checked })
          }
        />
        <div className="settings-row settings-row--stacked">
          <label htmlFor="saturation" className="ui-choice-text">
            {t("appearance.saturation")}
            <small>{t("appearance.saturationHint")}</small>
          </label>
          <Select
            id="saturation"
            value={preferences.saturation}
            onChange={(event) => {
              const saturation = event.target.value;
              if (isSaturation(saturation)) preferences.patch({ saturation });
            }}
          >
            {SATURATIONS.map(({ key }) => (
              <option key={key} value={key}>
                {t(`appearance.saturation.s${key}`)}
              </option>
            ))}
          </Select>
        </div>
        {canLimitHdr() ? (
          <Switch
            className="settings-row"
            label={t("appearance.hdrLimit")}
            description={t("appearance.hdrLimitHint")}
            checked={preferences.hdrLimit}
            onChange={(event) =>
              preferences.patch({ hdrLimit: event.target.checked })
            }
          />
        ) : null}
        <div className="settings-row settings-row--stacked">
          <label htmlFor="reduced-motion" className="ui-choice-text">
            {t("appearance.reducedMotion")}
            <small>{t(`appearance.motion.${preferences.motion}Hint`)}</small>
          </label>
          <Select
            id="reduced-motion"
            value={preferences.motion}
            onChange={(event) => {
              const motion = event.target.value;
              if (isMotionChoice(motion)) preferences.patch({ motion });
            }}
          >
            {MOTION_CHOICES.map((choice) => (
              <option key={choice} value={choice}>
                {t(`appearance.motion.${choice}`)}
              </option>
            ))}
          </Select>
        </div>
        <div className="settings-row settings-row--stacked">
          <label htmlFor="app-icon" className="ui-choice-text">
            {t("appearance.appIcon")}
            <small>{t("appearance.appIconHint")}</small>
          </label>
          <div className="settings-app-icon">
            <img
              src={APP_ICONS[preferences.appIcon]}
              alt=""
              width={37}
              height={37}
            />
            <Select
              id="app-icon"
              value={preferences.appIcon}
              onChange={(event) => {
                const appIcon = event.target.value;
                if (isAppIcon(appIcon)) preferences.patch({ appIcon });
              }}
            >
              {Object.entries(ICON_LABELS).map(([icon, label]) => (
                <option key={icon} value={icon}>
                  {t(label)}
                </option>
              ))}
            </Select>
          </div>
        </div>
        <p className="settings-hint settings-accessibility">
          <a
            href={accessibilityUrl(locale)}
            target="_blank"
            rel="noopener"
            className="settings-link"
          >
            {t("appearance.accessibility")}
          </a>
        </p>
      </SettingsGroup>

      <MessageSettings />
    </>
  );
}
