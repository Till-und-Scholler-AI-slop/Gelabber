// The public landing page (GEL-535): Tokyo Night Midnight Room Terminal
// (Continuous 80-Column Transcript) with an authentic Gelabber #Sofa
// multi-stream voice room preview, real app chat screenshot, Docker Compose
// self-hosting, desktop releases, and dual Tokyo Night / Tokyo Night Day theme.
// Static prerendered HTML progressively enhanced by landing.ts; works cleanly
// without JavaScript as well.

import { translateIn } from "../i18n/catalog.ts";
import { language } from "../i18n/catalogs/language.ts";
import { public as publicPages } from "../i18n/catalogs/public.ts";
import { LOCALES, type Locale } from "../i18n/locale.ts";
import { KEY, value } from "./keys.ts";
import { PublicFrame } from "./PublicFrame.tsx";
import { If } from "./Template.tsx";
import { SELF_HOST_COMMANDS, textsIn } from "./text.ts";
import {
  feedbackUrl,
  LEGAL_PAGES,
  landingUrl,
  legalUrl,
  otherLocale,
} from "./urls.ts";

const LEGAL_KEYS = {
  imprint: KEY.imprint,
  privacy: KEY.privacy,
  terms: KEY.terms,
} as const;

const LIVE_STREAMS = [
  {
    id: "mira",
    name: "Mira",
    viewers: "2",
    src: "/images/landing/terminal/stream-mira.webp",
    altKey: "landing.room.streamMiraAlt" as const,
  },
  {
    id: "jonas",
    name: "Jonas",
    viewers: "1",
    src: "/images/landing/terminal/stream-jonas.webp",
    altKey: "landing.room.streamJonasAlt" as const,
  },
  {
    id: "lena",
    name: "Lena",
    viewers: "3",
    src: "/images/landing/terminal/stream-lena.webp",
    altKey: "landing.room.streamLenaAlt" as const,
  },
] as const;

/** "Request an invite": a link, or mail with a subject, else nothing. */
function InviteButton({
  locale,
  className = "cmd-btn cmd-btn--primary",
}: {
  locale: Locale;
  className?: string;
}) {
  const text = textsIn(locale);
  const label = text("landing.cta.invite");
  const subject = encodeURIComponent(text("landing.invite.subject"));
  return (
    <>
      <If when={KEY.inviteUrl}>
        <a className={className} href={value(KEY.inviteUrl)}>
          <span className="cmd-btn__bracket" aria-hidden="true">
            [
          </span>{" "}
          <span>{label}</span>{" "}
          <span className="cmd-btn__bracket" aria-hidden="true">
            ]
          </span>
        </a>
      </If>
      <If when={KEY.inviteEmail}>
        <a
          className={className}
          href={`mailto:${value(KEY.inviteEmail)}?subject=${subject}`}
        >
          <span className="cmd-btn__bracket" aria-hidden="true">
            [
          </span>{" "}
          <span>{label}</span>{" "}
          <span className="cmd-btn__bracket" aria-hidden="true">
            ]
          </span>
        </a>
      </If>
    </>
  );
}

/** Tokyo Night / Tokyo Night Day toggle enhanced by landing.ts. */
function ThemeToggleButton({ locale }: { locale: Locale }) {
  const text = textsIn(locale);
  return (
    <button
      type="button"
      className="term-util-btn"
      data-theme-toggle=""
      data-label-light={text("theme.light")}
      data-label-dark={text("theme.dark")}
      data-aria-to-light={text("theme.toggleToLight")}
      data-aria-to-dark={text("theme.toggleToDark")}
      aria-label={text("theme.label")}
    >
      <svg
        className="theme-icon theme-icon--sun"
        width={14}
        height={14}
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth={1.8}
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden="true"
      >
        <circle cx="12" cy="12" r="4" />
        <path d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32 1.41 1.41M2 12h2m16 0h2M4.93 19.07l1.41-1.41m11.32-11.32 1.41-1.41" />
      </svg>
      <svg
        className="theme-icon theme-icon--moon"
        width={14}
        height={14}
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth={1.8}
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden="true"
      >
        <path d="M21 12.79A9 9 0 1 1 11.21 3a7 7 0 0 0 9.79 9.79Z" />
      </svg>
      <span data-theme-label="">{text("theme.light")}</span>
    </button>
  );
}

/** Authentic Gelabber voice-room live stream showcase inside the terminal frame. */
function LiveRoomShowcase({ locale }: { locale: Locale }) {
  const text = textsIn(locale);
  return (
    <div
      className="watch-frame"
      data-watch-frame=""
      data-view="grid"
      data-focused="mira"
    >
      <div className="watch-frame__cmdbar">
        <span className="watch-cmd">
          <span className="cmd-prompt" aria-hidden="true">
            $
          </span>{" "}
          {/* i18n-ok */}./watch --room #sofa --sfu mediasoup
        </span>
        <span className="watch-frame__preview-tag">
          {text("landing.room.previewLabel")}
        </span>
      </div>

      {/* Real Gelabber VoiceRoom header bar (matching docs/assets/readme-voice.png) */}
      <div className="app-room">
        <div className="app-room__header">
          <div className="app-room__title">
            <svg
              width={16}
              height={16}
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth={1.8}
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" />
              <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
              <path d="M19.07 4.93a10 10 0 0 1 0 14.14" />
            </svg>
            <strong className="app-room__name">
              {text("landing.room.name")}
            </strong>
            <span className="app-room__meta">
              {text("landing.room.summary")}
            </span>
          </div>

          <div
            className="app-room__views"
            role="group"
            aria-label={text("landing.room.viewLabel")}
          >
            <button
              type="button"
              className="room-view-btn is-active"
              data-room-view="grid"
              aria-pressed="true"
            >
              <svg
                width={14}
                height={14}
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth={1.8}
                aria-hidden="true"
              >
                <rect x="3" y="3" width="7" height="7" rx="1" />
                <rect x="14" y="3" width="7" height="7" rx="1" />
                <rect x="3" y="14" width="7" height="7" rx="1" />
                <rect x="14" y="14" width="7" height="7" rx="1" />
              </svg>
              <span>{text("landing.room.grid")}</span>
            </button>
            <button
              type="button"
              className="room-view-btn"
              data-room-view="focus"
              aria-pressed="false"
            >
              <svg
                width={14}
                height={14}
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth={1.8}
                aria-hidden="true"
              >
                <rect x="3" y="3" width="18" height="12" rx="1.5" />
                <rect x="3" y="18" width="5" height="3" rx="0.8" />
                <rect x="10" y="18" width="5" height="3" rx="0.8" />
                <rect x="17" y="18" width="4" height="3" rx="0.8" />
              </svg>
              <span>{text("landing.room.focus")}</span>
            </button>
          </div>
        </div>

        {/* Simultaneous live gameplay tiles styled like real Gelabber VoiceTile */}
        <div className="app-room__grid" data-room-grid="">
          {LIVE_STREAMS.map((stream) => (
            <button
              key={stream.id}
              type="button"
              className="stream-tile"
              data-stream-tile={stream.id}
              aria-label={`${stream.name} ${text("landing.room.liveBadge")}`}
            >
              <img
                src={stream.src}
                width={1218}
                height={702}
                alt={text(stream.altKey)}
                loading="eager"
              />
              <span className="stream-tile__pill">
                <span className="stream-tile__live">
                  {text("landing.room.liveBadge")}
                </span>
                <span className="stream-tile__who">{stream.name}</span>
                <span className="stream-tile__sep" aria-hidden="true">
                  |
                </span>
                <span className="stream-tile__viewers" aria-hidden="true">
                  <svg
                    width={12}
                    height={12}
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth={2}
                  >
                    <path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6-10-6-10-6Z" />
                    <circle cx="12" cy="12" r="3" />
                  </svg>
                  {stream.viewers}
                </span>
              </span>
            </button>
          ))}
        </div>

        {/* Matcha-green active voice bar matching both comp-2 and real Gelabber call footer */}
        <div className="voice-status" role="status">
          <div className="voice-status__left">
            <svg
              className="voice-status__signal"
              width={16}
              height={14}
              viewBox="0 0 16 14"
              fill="currentColor"
              aria-hidden="true"
            >
              <rect x="0" y="9" width="2.5" height="5" rx="0.7" />
              <rect x="4.5" y="6" width="2.5" height="8" rx="0.7" />
              <rect x="9" y="3" width="2.5" height="11" rx="0.7" />
              <rect x="13.5" y="0" width="2.5" height="14" rx="0.7" />
            </svg>
            <strong className="voice-status__state">
              {text("landing.room.connected")}
            </strong>
            <span className="voice-status__sep" aria-hidden="true">
              ·
            </span>
            <span className="voice-status__channel">
              {text("landing.room.name")} · {text("landing.room.server")}
            </span>
            <span className="voice-status__sep voice-status__hide-sm" aria-hidden="true">
              ·
            </span>
            <span className="voice-status__noise voice-status__hide-sm">
              {text("landing.room.noise")}
            </span>
          </div>

          <div className="voice-status__right" aria-hidden="true">
            <div className="voice-avatars">
              <span className="voice-avatar voice-avatar--speaking">
                {/* i18n-ok */}M
              </span>
              <span className="voice-avatar voice-avatar--jonas">
                {/* i18n-ok */}J
              </span>
              <span className="voice-avatar voice-avatar--lena">
                {/* i18n-ok */}L
              </span>
              <span className="voice-avatar voice-avatar--ada">
                {/* i18n-ok */}A
              </span>
            </div>
            <div className="voice-icons">
              <svg width={15} height={15} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.8}>
                <path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z" />
                <path d="M19 10v2a7 7 0 0 1-14 0v-2M12 19v3" />
              </svg>
              <svg width={15} height={15} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.8}>
                <path d="M3 18v-6a9 9 0 0 1 18 0v6" />
                <path d="M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3ZM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3Z" />
              </svg>
              <svg className="voice-icons__live" width={15} height={15} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.8}>
                <rect x="2" y="4" width="20" height="14" rx="2" />
                <path d="M8 21h8M12 18v3" />
              </svg>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

export function LandingPage({
  locale,
  stylesheet,
  script,
}: {
  locale: Locale;
  stylesheet: string;
  script?: string;
}) {
  const text = textsIn(locale);
  const other = otherLocale(locale);
  const releasesUrl = `${value(KEY.sourceUrl)}/releases/latest`;
  const issuesUrl = `${value(KEY.sourceUrl)}/issues`;

  return (
    <PublicFrame
      locale={locale}
      title={text("meta.landingTitle")}
      description={text("landing.hero.lead")}
      stylesheet={stylesheet}
      script={script}
      bodyClass="landing-body"
      paths={{ de: landingUrl("de"), en: landingUrl("en") }}
      defaultPath="/"
      image={`/images/landing/app-${locale}.png`}
    >
      <a className="skip-link" href="#main-story">
        {text("landing.skipToContent")}
      </a>

      {/* Subtle 2.5D Tokyo Night scanline glass & ambient depth plane */}
      <div className="crt-backdrop" data-crt-backdrop="" aria-hidden="true">
        <div className="crt-backdrop__scanlines" />
        <div className="crt-backdrop__glow" data-parallax-glow="" />
      </div>

      {/* Sticky Top Terminal Prompt Bar (matches approved Option B comp) */}
      <header className="term-bar" id="top">
        <div className="term-bar__inner">
          <a className="term-prompt" href="#top">
            <span className="term-prompt__text">
              {/* i18n-ok */}gelabber
              <span className="term-prompt__host">
                {/* i18n-ok */}@tokyo-night:~/sofa
              </span>
              {/* i18n-ok */}$
            </span>
            <span className="term-prompt__cursor" aria-hidden="true" />
          </a>

          <nav
            className="term-nav"
            aria-label={text("landing.nav.label")}
          >
            <a className="term-nav__link is-active" href="#live" data-nav-link="live">
              {text("landing.nav.live")}
            </a>
            <a className="term-nav__link" href="#privat" data-nav-link="privat">
              {text("landing.nav.private")}
            </a>
            <a className="term-nav__link" href="#self-host" data-nav-link="self-host">
              {text("landing.nav.selfHost")}
            </a>
            <a className="term-nav__link" href="#download" data-nav-link="download">
              {text("landing.nav.download")}
            </a>
            <a className="term-nav__link" href={value(KEY.sourceUrl)}>
              {text("landing.nav.source")}
            </a>
          </nav>

          <div className="term-utils">
            <ThemeToggleButton locale={locale} />
            <a
              className="term-util-link"
              href={landingUrl(other)}
              hrefLang={other}
              lang={other}
            >
              {other.toUpperCase()}
            </a>
            <a className="term-util-link term-util-link--signin" href="/login">
              {text("landing.nav.signIn")}
            </a>
          </div>
        </div>
      </header>

      <main id="main-story" className="term-main">
        {/* ==============================================================
            HERO: MONUMENTAL GELABBER█ + CORAL BETA FRAME + LIVE #SOFA ROOM
           ============================================================== */}
        <section className="term-hero" aria-labelledby="cover-heading">
          <div className="term-hero__top">
            <h1 id="cover-heading" className="hero-wordmark">
              {/* i18n-ok */}GELABBER
              <span className="hero-wordmark__cursor" aria-hidden="true" />
            </h1>

            <aside className="beta-panel" role="note">
              <p className="beta-panel__title">
                {text("landing.hero.betaTitle")}
              </p>
              <p className="beta-panel__body">
                {text("landing.hero.betaBody")}{" "}
                <span className="beta-panel__links">
                  <If when={KEY.feedback}>
                    <a className="beta-link" href={feedbackUrl(locale)}>
                      {text("landing.hero.betaFeedback")}
                    </a>
                  </If>
                  <a className="beta-link" href={issuesUrl}>
                    {text("landing.hero.betaIssues")}
                  </a>
                </span>
              </p>
            </aside>
          </div>

          <p className="hero-lead">
            <span className="hero-lead__caret" aria-hidden="true">
              &gt;
            </span>{" "}
            {text("landing.hero.lead")}
          </p>

          <div className="hero-actions">
            <InviteButton locale={locale} />
            <a className="cmd-btn cmd-btn--cyan" href="#download">
              <span className="cmd-btn__bracket" aria-hidden="true">
                [
              </span>{" "}
              <span>{text("landing.cta.desktopShort")}</span>{" "}
              <span className="cmd-btn__bracket" aria-hidden="true">
                ]
              </span>
            </a>
            <a className="cmd-btn cmd-btn--violet" href="#self-host">
              <span className="cmd-btn__bracket" aria-hidden="true">
                [
              </span>{" "}
              <span>{text("landing.cta.selfHost")}</span>{" "}
              <span className="cmd-btn__bracket" aria-hidden="true">
                ]
              </span>
            </a>
          </div>

          <LiveRoomShowcase locale={locale} />
        </section>

        {/* ==============================================================
            SECTION 01: REAL APP CHAT & MULTI-LIVE ARCHITECTURE
           ============================================================== */}
        <section
          id="live"
          className="term-section"
          data-section="live"
          aria-labelledby="lives-heading"
        >
          <div className="term-section__cmd" aria-hidden="true">
            <span className="cmd-prompt">$</span>{" "}
            {/* i18n-ok */}./gelabber --view chat --room #allgemein
          </div>

          <div className="split-band">
            <div className="split-band__copy">
              <h2 id="lives-heading">{text("landing.lives.title")}</h2>
              <p className="term-body">{text("landing.lives.body")}</p>
              <p className="term-detail">{text("landing.lives.detail")}</p>
            </div>

            <figure className="app-shot-frame" data-parallax-card="">
              <img
                src={`/images/landing/app-${locale}.png`}
                width={1280}
                height={800}
                alt={text("landing.screenshotAlt")}
              />
            </figure>
          </div>
        </section>

        {/* ==============================================================
            SECTION 02: PRIVATE BY DEFAULT & MIT OPEN SOURCE
           ============================================================== */}
        <section
          id="privat"
          className="term-section"
          data-section="privat"
          aria-labelledby="private-heading"
        >
          <div className="term-section__cmd" aria-hidden="true">
            <span className="cmd-prompt">$</span>{" "}
            {/* i18n-ok */}./status --privacy --licence
          </div>

          <div className="dual-band">
            <div className="dual-band__col">
              <h2 id="private-heading">{text("landing.private.title")}</h2>
              <p className="term-body">{text("landing.private.body")}</p>

              <dl className="spec-table">
                <div className="spec-table__row">
                  <dt>{text("landing.private.specAccessKey")}</dt>
                  <dd>{text("landing.private.specAccessVal")}</dd>
                </div>
                <div className="spec-table__row">
                  <dt>{text("landing.private.specMediaKey")}</dt>
                  <dd>{text("landing.private.specMediaVal")}</dd>
                </div>
                <div className="spec-table__row">
                  <dt>{text("landing.private.specAudioKey")}</dt>
                  <dd>{text("landing.private.specAudioVal")}</dd>
                </div>
              </dl>
            </div>

            <div className="dual-band__col dual-band__col--bordered">
              <h3>{text("landing.open.title")}</h3>
              <p className="term-body">{text("landing.open.body")}</p>
              <div className="band-actions">
                <a
                  className="cmd-btn cmd-btn--violet"
                  href={value(KEY.sourceUrl)}
                >
                  <span className="cmd-btn__bracket" aria-hidden="true">
                    [
                  </span>{" "}
                  <span>{text("landing.nav.sourcePlain")}</span>{" "}
                  <span className="cmd-btn__bracket" aria-hidden="true">
                    ]
                  </span>
                </a>
              </div>
            </div>
          </div>
        </section>

        {/* ==============================================================
            SECTION 03: SELF-HOSTING WITH DOCKER COMPOSE
           ============================================================== */}
        <section
          id="self-host"
          className="term-section"
          data-section="self-host"
          aria-labelledby="self-host-heading"
        >
          <div className="term-section__cmd" aria-hidden="true">
            <span className="cmd-prompt">$</span>{" "}
            {/* i18n-ok */}cat deploy/compose/README
          </div>

          <div className="host-band">
            <div className="host-band__copy">
              <h2 id="self-host-heading">{text("landing.selfHost.title")}</h2>
              <p className="term-body">{text("landing.selfHost.body")}</p>
              <div className="band-actions">
                <a
                  className="cmd-btn cmd-btn--primary"
                  href={value(KEY.guideUrl)}
                >
                  <span className="cmd-btn__bracket" aria-hidden="true">
                    [
                  </span>{" "}
                  <span>{text("landing.selfHost.guide")}</span>{" "}
                  <span className="cmd-btn__bracket" aria-hidden="true">
                    ]
                  </span>
                </a>
              </div>
            </div>

            <div className="code-terminal">
              <div className="code-terminal__head">
                <span className="code-terminal__path">
                  {/* i18n-ok */}deploy/compose
                </span>
                <button
                  type="button"
                  className="copy-btn"
                  data-copy-commands=""
                  data-label-default={text("landing.selfHost.copy")}
                  data-label-copied={text("landing.selfHost.copied")}
                >
                  {text("landing.selfHost.copy")}
                </button>
              </div>
              <pre data-self-host-code="">
                <code>{SELF_HOST_COMMANDS.join("\n")}</code>
              </pre>
            </div>
          </div>
        </section>

        {/* ==============================================================
            SECTION 04: DESKTOP APP, BETA DOWNLOAD NOTICE & JOIN
           ============================================================== */}
        <section
          id="download"
          className="term-section term-section--finale"
          data-section="download"
          aria-labelledby="download-heading"
        >
          <div className="term-section__cmd" aria-hidden="true">
            <span className="cmd-prompt">$</span>{" "}
            {/* i18n-ok */}./release --latest --beta
          </div>

          <div className="dual-band">
            <div className="dual-band__col">
              <h2 id="download-heading">{text("landing.download.title")}</h2>
              <p className="term-body">{text("landing.download.body")}</p>
              <div className="band-actions">
                <a className="cmd-btn cmd-btn--cyan" href={releasesUrl}>
                  <span className="cmd-btn__bracket" aria-hidden="true">
                    [
                  </span>{" "}
                  <span>{text("landing.download.cta")}</span>{" "}
                  <span className="cmd-btn__bracket" aria-hidden="true">
                    ]
                  </span>
                </a>
              </div>
              <p className="term-meta">
                {text("landing.download.platforms")}{" "}
                {/* Settings › App after signing in; offers the copyable server address (GEL-274). */}
                <a href="/settings/app">{text("landing.desktop.link")}</a>
              </p>
              <div className="beta-panel beta-panel--inline" role="note">
                <p className="beta-panel__body">{text("landing.download.beta")}</p>
              </div>
            </div>

            <div className="dual-band__col dual-band__col--bordered">
              <h3>{text("landing.join.title")}</h3>
              <p className="term-body">{text("landing.join.body")}</p>
              <div className="band-actions">
                <InviteButton locale={locale} />
                <a className="cmd-btn cmd-btn--ghost" href="/login">
                  <span className="cmd-btn__bracket" aria-hidden="true">
                    [
                  </span>{" "}
                  <span>{text("landing.nav.signIn")}</span>{" "}
                  <span className="cmd-btn__bracket" aria-hidden="true">
                    ]
                  </span>
                </a>
              </div>

              <If when={KEY.contactEmail}>
                <div className="managed-block">
                  <h3>{text("landing.managed.title")}</h3>
                  <p className="term-body">{text("landing.managed.body")}</p>
                  <a
                    className="term-inline-link"
                    href={`mailto:${value(KEY.contactEmail)}`}
                  >
                    {translateIn(
                      locale,
                      publicPages,
                      "landing.managed.write",
                      { email: value(KEY.contactEmail) },
                    )}
                  </a>
                </div>
              </If>
            </div>
          </div>
        </section>
      </main>

      {/* Iconic Tokyo Night tmux-style bottom status bar footer */}
      <footer className="public-footer public-footer--terminal">
        <div className="public-footer__inner">
          <p className="footer-badge">{text("landing.footer.licence")}</p>
          <nav aria-label={text("landing.footer.label")}>
            {LEGAL_PAGES.map((page) => (
              <If key={page} when={LEGAL_KEYS[page]}>
                <a href={legalUrl(locale, page)}>{text(`legal.${page}`)}</a>
              </If>
            ))}
            <If when={KEY.feedback}>
              <a href={feedbackUrl(locale)}>{text("feedback.link")}</a>
            </If>
            <a href={value(KEY.sourceUrl)}>
              {text("landing.nav.sourcePlain")}
            </a>
            <span className="public-footer__languages">
              {LOCALES.map((lang) => (
                <a
                  key={lang}
                  href={landingUrl(lang)}
                  hrefLang={lang}
                  lang={lang}
                  aria-current={lang === locale ? "page" : undefined}
                >
                  {translateIn(lang, language, `option.${lang}`)}
                </a>
              ))}
            </span>
          </nav>
        </div>
      </footer>
    </PublicFrame>
  );
}
