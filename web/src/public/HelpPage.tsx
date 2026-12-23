// The help pages (GEL-206): the list and one short page each on the
// microphone, going live and invites. Static HTML without script or
// operator values, so the container always publishes them. They have the
// legal pages' layout, with their own list on the left.

import { translateIn } from "../i18n/catalog.ts";
import { public as publicPages } from "../i18n/catalogs/public.ts";
import type { Locale } from "../i18n/locale.ts";
import { LegalTop } from "./LegalPage.tsx";
import { type PageAssets, PublicFrame } from "./PublicFrame.tsx";
import { type PlainKey, textsIn } from "./text.ts";
import {
  accessibilityUrl,
  HELP_PAGES,
  helpUrl,
  otherLocale,
  type HelpPageId,
} from "./urls.ts";

export type Section = {
  title: PlainKey;
  /** What to do, one after the other. */
  steps?: readonly PlainKey[];
  /** What to check or know, in any order. */
  checks?: readonly PlainKey[];
  paragraphs?: readonly PlainKey[];
};

export function Sections({
  locale,
  sections,
}: {
  locale: Locale;
  sections: readonly Section[];
}) {
  const text = textsIn(locale);
  const items = (keys: readonly PlainKey[]) =>
    keys.map((key) => <li key={key}>{text(key)}</li>);
  return sections.map((section) => (
    <section key={section.title}>
      <h2>{text(section.title)}</h2>
      {section.steps ? <ol>{items(section.steps)}</ol> : null}
      {section.checks ? <ul>{items(section.checks)}</ul> : null}
      {section.paragraphs?.map((key) => (
        <p key={key}>{text(key)}</p>
      ))}
    </section>
  ));
}

const SECTIONS: Record<HelpPageId, readonly Section[]> = {
  index: [{ title: "help.keys.title", paragraphs: ["help.keys.body"] }],
  microphone: [
    {
      title: "help.microphone.choose.title",
      paragraphs: ["help.microphone.choose.body"],
    },
    {
      title: "help.microphone.test.title",
      paragraphs: ["help.microphone.test.body"],
    },
    {
      title: "help.microphone.silent.title",
      checks: [
        "help.microphone.silent.muted",
        "help.microphone.silent.ptt",
        "help.microphone.silent.browser",
        "help.microphone.silent.device",
      ],
    },
    {
      title: "help.microphone.noise.title",
      paragraphs: ["help.microphone.noise.body"],
    },
  ],
  live: [
    {
      title: "help.live.start.title",
      steps: [
        "help.live.start.join",
        "help.live.start.open",
        "help.live.start.source",
      ],
      paragraphs: ["help.live.start.who"],
    },
    { title: "help.live.sound.title", paragraphs: ["help.live.sound.body"] },
    {
      title: "help.live.picture.title",
      paragraphs: ["help.live.picture.body"],
    },
    { title: "help.live.end.title", paragraphs: ["help.live.end.body"] },
    { title: "help.live.phone.title", paragraphs: ["help.live.phone.body"] },
  ],
  invites: [
    {
      title: "help.invites.send.title",
      paragraphs: ["help.invites.send.body", "help.invites.send.missing"],
    },
    {
      title: "help.invites.options.title",
      paragraphs: ["help.invites.options.body"],
    },
    {
      title: "help.invites.revoke.title",
      paragraphs: ["help.invites.revoke.body"],
    },
    {
      title: "help.invites.join.title",
      paragraphs: ["help.invites.join.body"],
    },
  ],
};

export function HelpPage({
  locale,
  page,
  assets,
}: {
  locale: Locale;
  page: HelpPageId;
  assets: PageAssets;
}) {
  const text = textsIn(locale);
  const name = text(`help.${page}`);
  return (
    <PublicFrame
      locale={locale}
      title={translateIn(locale, publicPages, "meta.pageTitle", { page: name })}
      description={text("meta.helpDescription")}
      assets={assets}
      paths={{ de: helpUrl("de", page), en: helpUrl("en", page) }}
    >
      <LegalTop
        locale={locale}
        otherPath={helpUrl(otherLocale(locale), page)}
      />
      <div className="public-container legal-layout">
        <nav className="legal-nav" aria-label={text("help.index")}>
          <ul>
            {HELP_PAGES.map((item) => (
              <li key={item}>
                <a
                  href={helpUrl(locale, item)}
                  aria-current={item === page ? "page" : undefined}
                >
                  {text(`help.${item}`)}
                </a>
              </li>
            ))}
          </ul>
        </nav>
        <main className="legal-content">
          <h1>{name}</h1>
          <div className="legal-text">
            {page === "index" ? (
              <ul>
                {HELP_PAGES.filter((item) => item !== "index").map((item) => (
                  <li key={item}>
                    <a href={helpUrl(locale, item)}>{text(`help.${item}`)}</a>
                  </li>
                ))}
                <li>
                  <a href={accessibilityUrl(locale)}>
                    {text("accessibility.title")}
                  </a>
                </li>
              </ul>
            ) : null}
            <Sections locale={locale} sections={SECTIONS[page]} />
          </div>
        </main>
      </div>
    </PublicFrame>
  );
}
