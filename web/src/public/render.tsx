// The public pages as templates, in German and English, written into
// dist/public-pages/templates/ by scripts/public-pages/prerender.mjs. The
// web container fills them in at start (keys.ts) and publishes only what
// the operator supplied.
//
// Template format, one marker per line so a line-based awk can read it:
//   {{KEY}}                          a value, HTML-escaped when filled in
//   <!--if:KEY--> … <!--end:KEY-->   a block, dropped when KEY is empty
//   <!--gelabber:fragment NAME-->    the operator's text for page NAME

import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { LOCALES } from "../i18n/locale.ts";
import { AccessibilityPage } from "./AccessibilityPage.tsx";
import { FeedbackPage } from "./FeedbackPage.tsx";
import { HelpPage } from "./HelpPage.tsx";
import { ImprintBody } from "./ImprintBody.tsx";
import { LandingPage } from "./LandingPage.tsx";
import { LegalPage } from "./LegalPage.tsx";
import { themesCss } from "./themes.ts";
import {
  accessibilityUrl,
  FEEDBACK_SLUGS,
  FEEDBACK_STATES,
  HELP_PAGES,
  helpUrl,
  LEGAL_PAGES,
  legalSlug,
} from "./urls.ts";

export { themesCss };

export type PublicTemplate = { file: string; html: string };

/** The hashed files scripts/public-pages/prerender.mjs built, as paths. */
export type BuiltAssets = {
  /** themes.ts, for every page. */
  themesCss: string;
  /** public.css, for every page. */
  publicCss: string;
  /** landing/landing.css, for the landing page after public.css. */
  landingCss: string;
  /** landing/client/early.ts, which runs before the landing page's first
   * paint. */
  earlyScript: string;
  /** landing/client/main.ts, everything else that moves or answers there. */
  landingScript: string;
};

/** Turns the stand-ins of Template.tsx into the template's marker lines. */
export function markerLines(markup: string): string {
  const open: string[] = [];
  return markup.replace(
    /<gelabber-if data-key="([A-Z_]+)">|<\/gelabber-if>|<gelabber-fragment data-name="([a-z]+)"><\/gelabber-fragment>/g,
    (tag, key: string | undefined, fragment: string | undefined) => {
      if (fragment) return `\n<!--gelabber:fragment ${fragment}-->\n`;
      if (key) {
        open.push(key);
        return `\n<!--if:${key}-->\n`;
      }
      const closed = open.pop();
      if (!closed) throw new Error(`public pages: unmatched ${tag}`);
      return `\n<!--end:${closed}-->\n`;
    },
  );
}

function document(element: ReactElement): string {
  return `<!doctype html>\n${markerLines(renderToStaticMarkup(element))}\n`;
}

/**
 * Every public page in both languages: `de/index.html`,
 * `de/impressum.html` … `en/terms.html`, and the feedback form with its
 * four answer pages, `de/feedback.html` and `de/feedback/gesendet.html` …
 * `en/feedback/error.html`, and the help pages, `de/hilfe.html` and
 * `de/hilfe/mikrofon.html` … `en/help/invites.html`, and the page on
 * accessibility, `de/barrierefreiheit.html` and `en/accessibility.html`. Only
 * the landing page gets scripts; nginx allows scripts on its two addresses
 * alone (nginx.conf).
 */
export function renderPublicTemplates(built: BuiltAssets): PublicTemplate[] {
  const page = { stylesheets: [built.themesCss, built.publicCss] };
  const landing = {
    stylesheets: [...page.stylesheets, built.landingCss],
    blockingScript: built.earlyScript,
    script: built.landingScript,
  };
  return LOCALES.flatMap((locale) => [
    {
      file: `${locale}/index.html`,
      html: document(<LandingPage locale={locale} assets={landing} />),
    },
    ...LEGAL_PAGES.map((legal) => ({
      file: `${locale}/${legalSlug(locale, legal)}.html`,
      html: document(
        <LegalPage locale={locale} page={legal} assets={page}>
          {legal === "imprint" ? <ImprintBody locale={locale} /> : null}
        </LegalPage>,
      ),
    })),
    ...FEEDBACK_STATES.map((state) => ({
      file: `${locale}/${FEEDBACK_SLUGS[locale][state]}.html`,
      html: document(
        <FeedbackPage locale={locale} state={state} assets={page} />,
      ),
    })),
    ...HELP_PAGES.map((help) => ({
      file: `${helpUrl(locale, help).slice(1)}.html`,
      html: document(<HelpPage locale={locale} page={help} assets={page} />),
    })),
    {
      file: `${accessibilityUrl(locale).slice(1)}.html`,
      html: document(<AccessibilityPage locale={locale} assets={page} />),
    },
  ]);
}
