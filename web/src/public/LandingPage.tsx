// The public landing page: the app itself, to be used at once, then what
// speaks for it (.impeccable/surfaces/web-src-public-landingpage-tsx.md).
// The HTML is the whole page: without a script it is complete and still.
// landing/client/ adds what answers and what moves; every link is a plain
// link.

import { DownloadIcon } from "../components/Icons.tsx";
import { translateIn } from "../i18n/catalog.ts";
import { language } from "../i18n/catalogs/language.ts";
import { LOCALES, type Locale } from "../i18n/locale.ts";
import { KEY, value } from "./keys.ts";
import { AppDemo, LivePicture } from "./landing/AppDemo.tsx";
import { ByHand } from "./landing/ByHand.tsx";
import { Ending } from "./landing/Ending.tsx";
import { Compare, Memory } from "./landing/Facts.tsx";
import { Features, Themes } from "./landing/Features.tsx";
import { Host, OpenSource } from "./landing/Host.tsx";
import { NoteMark, Notes } from "./landing/Notes.tsx";
import { Brand, type PageAssets, PublicFrame } from "./PublicFrame.tsx";
import { If } from "./Template.tsx";
import { type LandingTexts, landingTextsIn, textsIn } from "./text.ts";
import {
  accessibilityUrl,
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

/** Half a disc in a ring: light on one side, dark on the other. */
function SchemeIcon() {
  return (
    <svg width={18} height={18} viewBox="0 0 20 20" aria-hidden="true">
      <circle
        cx={10}
        cy={10}
        r={7.25}
        fill="none"
        stroke="currentColor"
        strokeWidth={1.5}
      />
      <path d="M10 5.25a4.75 4.75 0 0 1 0 9.5Z" fill="currentColor" />
    </svg>
  );
}

function Bar({ locale, text }: { locale: Locale; text: LandingTexts }) {
  const other = otherLocale(locale);
  return (
    <header className="lp-bar">
      <Brand />
      <nav aria-label={text("nav.label")}>
        <a href="#features">{text("nav.features")}</a>
        <a href="#host">{text("nav.host")}</a>
        <a href={value(KEY.sourceUrl)}>{/* i18n-ok */}GitHub</a>
      </nav>
      <div className="lp-bar-end">
        <a
          className="lp-bar-language"
          href={landingUrl(other)}
          hrefLang={other}
          lang={other}
          aria-label={translateIn(other, language, `option.${other}`)}
        >
          {other.toUpperCase()}
        </a>
        <button
          type="button"
          className="lp-bar-scheme"
          data-scheme-button
          aria-label={text("nav.scheme")}
        >
          <SchemeIcon />
        </button>
        <a className="lp-bar-sign-in" href="/login">
          {text("nav.signIn")}
        </a>
        <a className="lp-bar-act lp-bar-download" href="#download">
          {text("nav.download")}
        </a>
        <a className="lp-bar-act lp-bar-sign-up" href="/register">
          {text("nav.signUp")}
        </a>
      </div>
    </header>
  );
}

/** Name, offer and the app; the script grows Mira's Live out of the app
 * until it fills the window (client/opening.ts). */
function Opening({ text }: { text: LandingTexts }) {
  return (
    <section className="lp-opening" data-opening>
      <div className="lp-stage">
        <div className="lp-column">
          <div className="lp-hero">
            <h1>{text("hero.title")}</h1>
            <p>{text("hero.lead")}</p>
            <div className="lp-actions">
              <a
                className="lp-button lp-button-accent"
                href="#download"
                data-download
                data-windows={text("hero.downloadWindows")}
                data-linux={text("hero.downloadLinux")}
              >
                <DownloadIcon size={18} />
                <span>{text("hero.download")}</span>
              </a>
              <a className="lp-button" href="/register">
                {text("hero.browser")}
              </a>
            </div>
          </div>
          <div className="lp-app">
            <canvas className="lp-glow" data-glow aria-hidden="true" />
            <AppDemo text={text} label={text("demo.label")} />
            <p className="lp-hint">
              <ByHand
                mouse={text("demo.hint")}
                touch={text("demo.hintTouch")}
              />
            </p>
          </div>
        </div>
        <div className="lp-quality" data-quality>
          <div className="lp-quality-frame">
            <div className="lp-quality-picture">
              <div className="lp-quality-sharp">
                <LivePicture stream="drive" />
              </div>
              <div className="lp-quality-soft" aria-hidden="true">
                <canvas data-stream="drive" />
              </div>
            </div>
            <div className="lp-quality-line" aria-hidden="true" />
            <input
              type="range"
              min={0}
              max={100}
              defaultValue={50}
              aria-label={text("quality.slider")}
            />
            <span className="lp-quality-tag lp-quality-low">
              720p <b>{/* i18n-ok */}30 FPS</b> {/* i18n-ok */}
            </span>
            <span className="lp-quality-tag lp-quality-high">
              4K <b>{/* i18n-ok */}60 FPS</b> {/* i18n-ok */}
            </span>
          </div>
          <div className="lp-quality-text">
            <h2>{text("quality.title")}</h2>
            <p>
              {text("quality.body")}
              <NoteMark id="streaming" />
            </p>
          </div>
          <p className="lp-quality-note">
            <span className="lp-quality-closer">{text("quality.closer")} </span>
            {text("quality.note")}
          </p>
        </div>
      </div>
    </section>
  );
}

function Footer({ locale, text }: { locale: Locale; text: LandingTexts }) {
  const legal = textsIn(locale);
  return (
    <footer className="lp-footer">
      <p>{text("footer.licence")}</p>
      <nav aria-label={text("footer.label")}>
        {LEGAL_PAGES.map((page) => (
          <If key={page} when={LEGAL_KEYS[page]}>
            <a href={legalUrl(locale, page)}>{legal(`legal.${page}`)}</a>
          </If>
        ))}
        <a href={accessibilityUrl(locale)}>{legal("accessibility.link")}</a>
        <If when={KEY.feedback}>
          <a href={feedbackUrl(locale)}>{legal("feedback.link")}</a>
        </If>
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
      </nav>
    </footer>
  );
}

export function LandingPage({
  locale,
  assets,
}: {
  locale: Locale;
  assets: PageAssets;
}) {
  const text = landingTextsIn(locale);
  const meta = textsIn(locale);
  return (
    <PublicFrame
      locale={locale}
      title={meta("meta.landingTitle")}
      description={meta("meta.landingDescription")}
      assets={assets}
      paths={{ de: landingUrl("de"), en: landingUrl("en") }}
      defaultPath="/"
      image={`/images/landing/app-${locale}.png`}
    >
      <canvas className="lp-field" data-field aria-hidden="true" />
      <Bar locale={locale} text={text} />
      <main>
        <Opening text={text} />
        <Themes locale={locale} text={text} />
        <Features text={text} />
        <Memory text={text} />
        <Compare text={text} />
        <OpenSource text={text} />
        <Host text={text} />
        <Ending text={text} />
        <Notes text={text} />
      </main>
      <Footer locale={locale} text={text} />
    </PublicFrame>
  );
}
