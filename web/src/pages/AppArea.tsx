// Settings › App & Hilfe: installing the app, its language, feedback and what
// support asks for, and at the end the version, what is new and the legal
// pages.

import { useState, type ReactNode } from "react";

import { useSession } from "../auth/session.ts";
import {
  PageRow,
  SelectRow,
  SettingRow,
  SettingsGroup,
} from "../components/SettingsRows.tsx";
import { CopyButton } from "../components/ui/CopyButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useFeedbackStatus } from "../feedback/queries.ts";
import { changeAccountLocale, changeTimeFormat } from "../i18n/account.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { language } from "../i18n/catalogs/language.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { formatTime } from "../i18n/format.ts";
import {
  currentTimeFormat,
  LOCALES,
  TIME_FORMATS,
  useCurrentLocale,
  type Locale,
  type TimeFormat,
} from "../i18n/locale.ts";
import { legalPageUrl, usePublicPages } from "../public/pages.ts";
import { accessibilityUrl, LEGAL_PAGES } from "../public/urls.ts";
import { InstallApp } from "../pwa/InstallApp.tsx";
import { copyText } from "../servers/clipboard.ts";
import { APP_VERSION } from "../version.ts";
import { entriesUpTo, WHATS_NEW } from "../whatsNew/whatsNew.ts";
import {
  instanceAddress,
  RELEASES_URL,
  supportText,
  WEB_LICENCES,
  webPlatform,
} from "./about.ts";

export function AppArea() {
  return (
    <>
      <LanguageSettings />
      <InstallApp />
      <Help />
      <About />
    </>
  );
}

/** A time that reads differently in every format. */
const EXAMPLE_TIME = new Date(2026, 0, 5, 15, 30);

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
    <SettingsGroup>
      <SelectRow<Locale>
        id="app-language"
        setting="language"
        label={t("choice")}
        // Each in its own language: whoever cannot read this one finds it.
        options={LOCALES.map((value) => ({
          value,
          label: t(`option.${value}`),
        }))}
        value={locale}
        onChange={async (next) => showSaved(await changeAccountLocale(next))}
      />
      <SelectRow<TimeFormat>
        id="time-format"
        setting="time-format"
        label={t("time.label")}
        hint={formatTime(EXAMPLE_TIME)}
        options={TIME_FORMATS.map((value) => ({
          value,
          label: t(`time.${value}`),
        }))}
        value={currentTimeFormat()}
        onChange={async (format) => showSaved(await changeTimeFormat(format))}
      />
      <InlineStatus status={status.status} />
    </SettingsGroup>
  );
}

function Help() {
  const t = useT(settings);
  const tc = useT(common);
  const feedback = useFeedbackStatus().data;
  const account = useSession((state) => state.user?.id);
  const { status, show, clear } = useInlineStatus();
  // The button says "Kopiert"; only a failure needs the line.
  const copy = async (): Promise<boolean> => {
    const platform = webPlatform(navigator.userAgent, t("about.app.web"));
    const done = await copyText(
      supportText(APP_VERSION, platform, {
        label: t("advanced.accountId"),
        id: account ?? "",
      }),
    );
    if (done) clear();
    else show({ tone: "error", message: t("about.app.copyFailed") });
    return done;
  };
  return (
    <SettingsGroup title={t("app.help")}>
      {feedback?.enabled ? (
        <PageRow
          area="feedback"
          label={t("area.feedback.label")}
          dot={feedback.unread > 0 && t("area.feedback.unread")}
        />
      ) : null}
      <SettingRow setting="support" label={t("app.support")} status={status}>
        <CopyButton variant="secondary" size="sm" onCopy={copy}>
          {tc("copy")}
        </CopyButton>
      </SettingRow>
    </SettingsGroup>
  );
}

/** How many versions there are to read about, this one first. */
const VERSIONS_SHOWN = 5;

export function About({ instance = instanceAddress() }: { instance?: string }) {
  const t = useT(settings);
  const locale = useCurrentLocale();
  const { legal } = usePublicPages();
  const [older, setOlder] = useState(false);
  const entries = entriesUpTo(WHATS_NEW, APP_VERSION).slice(0, VERSIONS_SHOWN);
  const current = entries.find(({ version }) => version === APP_VERSION);
  const past = entries.filter((entry) => entry !== current);
  return (
    <SettingsGroup setting="about" title={t("app.about")}>
      <div className="about-version">
        <h4>{t("about.whatsNew.version", { version: APP_VERSION })}</h4>
        {current ? <p>{current[locale]}</p> : null}
      </div>
      {older
        ? past.map((entry) => (
            <div key={entry.version} className="about-version">
              <h4>{t("about.whatsNew.version", { version: entry.version })}</h4>
              <p>{entry[locale]}</p>
            </div>
          ))
        : null}
      <div className="about-links">
        {past.length > 0 && !older ? (
          <button
            type="button"
            className="settings-link"
            onClick={() => setOlder(true)}
          >
            {t("app.olderVersions")}
          </button>
        ) : (
          <AboutLink href={RELEASES_URL}>
            {t("about.app.releaseNotes")}
          </AboutLink>
        )}
        {LEGAL_PAGES.map((id) => {
          const urls = legal[id];
          const href = urls && legalPageUrl(urls, locale);
          return href ? (
            <AboutLink key={id} href={href}>
              {t(`about.legal.${id}`)}
            </AboutLink>
          ) : null;
        })}
        <AboutLink href={accessibilityUrl(locale)}>
          {t("appearance.accessibility")}
        </AboutLink>
      </div>
      <details className="about-licences">
        <summary>{t("about.licences.title")}</summary>
        <div className="about-links">
          {WEB_LICENCES.map(({ name, href }) => (
            <AboutLink key={href} href={href}>
              {name}
            </AboutLink>
          ))}
          <AboutLink href="/emoji-license.txt">
            {t("about.licences.emoji")}
          </AboutLink>
        </div>
      </details>
      <p className="setting-hint">{instance}</p>
    </SettingsGroup>
  );
}

/** In a new tab: in this one, a link would end a running call. */
function AboutLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a href={href} target="_blank" rel="noreferrer" className="settings-link">
      {children}
    </a>
  );
}
