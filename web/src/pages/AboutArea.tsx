// Settings → Über: version and platform, what is new, this instance and its
// legal pages, third-party licences.

import { useLocation } from "@tanstack/react-router";
import { useEffect, type ReactNode } from "react";

import { SettingsGroup } from "../components/SettingsGroup.tsx";
import { CopyButton } from "../components/ui/CopyButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { useCurrentLocale, type Locale } from "../i18n/locale.ts";
import { legalPageUrl, usePublicPages } from "../public/pages.ts";
import { LEGAL_PAGES } from "../public/urls.ts";
import { copyText } from "../servers/clipboard.ts";
import { APP_VERSION } from "../version.ts";
import {
  entriesUpTo,
  WHATS_NEW,
  WHATS_NEW_SECTION,
} from "../whatsNew/whatsNew.ts";
import {
  aboutCopyText,
  instanceAddress,
  releaseNotesUrl,
  WEB_LICENCES,
  webPlatform,
} from "./about.ts";

/** In a new tab: in this one, a link would end a running call. */
function AboutLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a href={href} target="_blank" rel="noreferrer" className="settings-link">
      {children}
    </a>
  );
}

/** How many versions "Was ist neu" lists. */
const WHATS_NEW_SHOWN = 5;

/** The newest versions' notes. Reached by its hash (the notice after an
 * update): in view, with the focus on it, after the page's own move to its
 * top and its heading (UserSettingsPage). */
function WhatsNewGroup({ locale }: { locale: Locale }) {
  const t = useT(settings);
  const wanted = useLocation({ select: (l) => l.hash === WHATS_NEW_SECTION });
  const entries = entriesUpTo(WHATS_NEW, APP_VERSION).slice(0, WHATS_NEW_SHOWN);

  useEffect(() => {
    if (!wanted) return;
    const frame = requestAnimationFrame(() => {
      const group = document.getElementById(WHATS_NEW_SECTION);
      group?.scrollIntoView({ block: "start" });
      group?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(frame);
  }, [wanted]);

  if (entries.length === 0) return null;
  return (
    <SettingsGroup id={WHATS_NEW_SECTION} title={t("about.whatsNew.title")}>
      <ul className="whats-new">
        {entries.map((entry) => (
          <li key={entry.version}>
            <h3>{t("about.whatsNew.version", { version: entry.version })}</h3>
            <p>{entry[locale]}</p>
          </li>
        ))}
      </ul>
    </SettingsGroup>
  );
}

export function AboutArea({
  agent = typeof navigator === "undefined" ? "" : navigator.userAgent,
  instance = instanceAddress(),
}: {
  agent?: string;
  instance?: string;
}) {
  const t = useT(settings);
  const locale = useCurrentLocale();
  const { legal } = usePublicPages();
  const { status, show, clear } = useInlineStatus();
  const platform = webPlatform(agent, t("about.app.web"));
  const legalLinks = LEGAL_PAGES.flatMap((id) => {
    const urls = legal[id];
    const href = urls && legalPageUrl(urls, locale);
    return href ? [{ id, href }] : [];
  });

  // The button says "Kopiert"; only a failure needs the line.
  const copy = async (): Promise<boolean> => {
    const done = await copyText(aboutCopyText(APP_VERSION, platform));
    if (done) clear();
    else show({ tone: "error", message: t("about.app.copyFailed") });
    return done;
  };

  return (
    <>
      <SettingsGroup title={t("about.app.title")}>
        <dl className="about-rows">
          <div>
            <dt>{t("about.app.version")}</dt>
            <dd>{APP_VERSION}</dd>
          </div>
          <div>
            <dt>{t("about.app.platform")}</dt>
            <dd>{platform}</dd>
          </div>
        </dl>
        <div className="settings-actions">
          <CopyButton variant="secondary" size="sm" onCopy={copy}>
            {t("about.app.copy")}
          </CopyButton>
          <AboutLink href={releaseNotesUrl(APP_VERSION)}>
            {t("about.app.releaseNotes")}
          </AboutLink>
          <InlineStatus status={status} />
        </div>
      </SettingsGroup>
      <WhatsNewGroup locale={locale} />
      <SettingsGroup title={t("about.instance.title")}>
        <dl className="about-rows">
          <div>
            <dt>{t("about.instance.address")}</dt>
            <dd>{instance}</dd>
          </div>
        </dl>
        {legalLinks.length > 0 ? (
          <nav className="about-links" aria-label={t("about.legal.label")}>
            {legalLinks.map(({ id, href }) => (
              <AboutLink key={id} href={href}>
                {t(`about.legal.${id}`)}
              </AboutLink>
            ))}
          </nav>
        ) : (
          <p className="settings-hint">{t("about.legal.none")}</p>
        )}
      </SettingsGroup>
      <SettingsGroup title={t("about.licences.title")}>
        <p className="settings-hint">{t("about.licences.hint")}</p>
        <ul className="about-links">
          {WEB_LICENCES.map(({ name, href }) => (
            <li key={href}>
              <AboutLink href={href}>{name}</AboutLink>
            </li>
          ))}
        </ul>
      </SettingsGroup>
    </>
  );
}
