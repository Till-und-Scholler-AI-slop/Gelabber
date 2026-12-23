// The page on keyboard use and accessibility (GEL-255): what there is, and
// what is missing. Static HTML without script or operator values, so the
// container always publishes it. PRODUCT.md, "Accessibility & Inclusion",
// names it: a change there changes this page too.

import { translateIn } from "../i18n/catalog.ts";
import { public as publicPages } from "../i18n/catalogs/public.ts";
import type { Locale } from "../i18n/locale.ts";
import { Linked } from "./FeedbackPage.tsx";
import { type Section, Sections } from "./HelpPage.tsx";
import { KEY } from "./keys.ts";
import { LegalNav, LegalTop } from "./LegalPage.tsx";
import { type PageAssets, PublicFrame } from "./PublicFrame.tsx";
import { If } from "./Template.tsx";
import { textsIn } from "./text.ts";
import { accessibilityUrl, feedbackUrl, otherLocale } from "./urls.ts";

const SECTIONS: readonly Section[] = [
  {
    title: "accessibility.keyboard.title",
    checks: [
      "accessibility.keyboard.tab",
      "accessibility.keyboard.lists",
      "accessibility.keyboard.menu",
      "accessibility.keyboard.escape",
      "accessibility.keyboard.focus",
    ],
  },
  {
    title: "accessibility.shortcuts.title",
    paragraphs: [
      "accessibility.shortcuts.open",
      "accessibility.shortcuts.examples",
      "accessibility.shortcuts.own",
    ],
  },
  {
    title: "accessibility.motion.title",
    paragraphs: ["accessibility.motion.system", "accessibility.motion.gifs"],
  },
  {
    title: "accessibility.text.title",
    paragraphs: ["accessibility.text.size", "accessibility.text.density"],
  },
  {
    title: "accessibility.contrast.title",
    paragraphs: [
      "accessibility.contrast.presets",
      "accessibility.contrast.own",
      "accessibility.contrast.saturation",
      "accessibility.contrast.hdr",
    ],
  },
  {
    title: "accessibility.reader.title",
    paragraphs: ["accessibility.reader.alt", "accessibility.reader.messages"],
  },
  {
    title: "accessibility.gaps.title",
    checks: [
      "accessibility.gaps.announce",
      "accessibility.gaps.rtl",
      "accessibility.gaps.captions",
      "accessibility.gaps.whiteboard",
      "accessibility.gaps.linuxMotion",
    ],
  },
];

export function AccessibilityPage({
  locale,
  assets,
}: {
  locale: Locale;
  assets: PageAssets;
}) {
  const text = textsIn(locale);
  const name = text("accessibility.title");
  return (
    <PublicFrame
      locale={locale}
      title={translateIn(locale, publicPages, "meta.pageTitle", { page: name })}
      description={text("meta.accessibilityDescription")}
      assets={assets}
      paths={{ de: accessibilityUrl("de"), en: accessibilityUrl("en") }}
    >
      <LegalTop
        locale={locale}
        otherPath={accessibilityUrl(otherLocale(locale))}
      />
      <div className="public-container legal-layout">
        <LegalNav locale={locale} current="accessibility" />
        <main className="legal-content">
          <h1>{name}</h1>
          <p className="legal-lead">{text("accessibility.lead")}</p>
          <div className="legal-text">
            <Sections locale={locale} sections={SECTIONS} />
            <If when={KEY.feedback}>
              <section>
                <h2>{text("accessibility.report.title")}</h2>
                <p>
                  <Linked
                    locale={locale}
                    k="accessibility.report.body"
                    href={feedbackUrl(locale)}
                  />
                </p>
              </section>
            </If>
          </div>
        </main>
      </div>
    </PublicFrame>
  );
}
