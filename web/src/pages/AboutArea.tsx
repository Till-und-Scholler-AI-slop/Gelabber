// Settings → Über: version and platform, this instance and its legal pages,
// third-party licences.

import type { ReactNode } from "react";

import { SettingsGroup } from "../components/SettingsGroup.tsx";
import { CopyButton } from "../components/ui/CopyButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { legalPageUrl, usePublicPages } from "../public/pages.ts";
import { LEGAL_PAGES } from "../public/urls.ts";
import { copyText } from "../servers/clipboard.ts";
import { APP_VERSION } from "../version.ts";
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
