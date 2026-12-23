// The public page templates (render.tsx): static, in both languages, with
// every optional part inside its block. Only the landing page loads
// scripts, its own two.
import { describe, expect, it } from "vitest";

import { shortcutGroups } from "../components/shortcutSheet.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { landing } from "../i18n/catalogs/landing.ts";
import { public as publicPages } from "../i18n/catalogs/public.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { formatNumber } from "../i18n/format.ts";
import { setLocale } from "../i18n/locale.ts";
import { MESSAGE_SCALES, UI_SCALES } from "../interface/preferences.ts";
import { ALT_TEXT_MAX } from "../messages/altText.ts";
import { LINUX_TARBALL_URL, WINDOWS_SETUP_URL } from "../pwa/desktopRelease.ts";
import { KEY } from "./keys.ts";
import { HOSTED, SOURCES } from "./landing/facts.ts";
import { markerLines, renderPublicTemplates } from "./render.tsx";

const BUILT = {
  themesCss: "/assets/themes-test.css",
  publicCss: "/assets/public-test.css",
  landingCss: "/assets/landing-test.css",
  earlyScript: "/assets/early-test.js",
  landingScript: "/assets/main-test.js",
};
const templates = renderPublicTemplates(BUILT);
const LANDING_FILES = ["de/index.html", "en/index.html"];
const byFile = new Map(templates.map((t) => [t.file, t.html]));
const page = (file: string) => byFile.get(file) ?? "";

const PUBLIC_URLS = [
  "/de/",
  "/en/",
  "/de/impressum",
  "/de/datenschutz",
  "/de/nutzungsbedingungen",
  "/en/imprint",
  "/en/privacy",
  "/en/terms",
  "/de/feedback",
  "/en/feedback",
  "/de/feedback/gesendet",
  "/de/feedback/danke",
  "/de/feedback/abgelaufen",
  "/de/feedback/fehler",
  "/en/feedback/sent",
  "/en/feedback/thanks",
  "/en/feedback/expired",
  "/en/feedback/error",
  "/de/hilfe",
  "/de/hilfe/mikrofon",
  "/de/hilfe/live",
  "/de/hilfe/einladungen",
  "/en/help",
  "/en/help/microphone",
  "/en/help/go-live",
  "/en/help/invites",
  "/de/barrierefreiheit",
  "/en/accessibility",
];

/** Where the landing page leads outside the instance. */
const OUTSIDE: readonly string[] = [
  LINUX_TARBALL_URL,
  WINDOWS_SETUP_URL,
  ...Object.values(HOSTED),
  ...Object.values(SOURCES),
];

const FEEDBACK_FILES = [
  "de/feedback.html",
  "de/feedback/abgelaufen.html",
  "de/feedback/danke.html",
  "de/feedback/fehler.html",
  "de/feedback/gesendet.html",
  "en/feedback.html",
  "en/feedback/error.html",
  "en/feedback/expired.html",
  "en/feedback/sent.html",
  "en/feedback/thanks.html",
];

const HELP_FILES = [
  "de/hilfe.html",
  "de/hilfe/mikrofon.html",
  "de/hilfe/live.html",
  "de/hilfe/einladungen.html",
  "en/help.html",
  "en/help/microphone.html",
  "en/help/go-live.html",
  "en/help/invites.html",
];

const ACCESSIBILITY_FILES = [
  "de/barrierefreiheit.html",
  "en/accessibility.html",
];

const LEGAL_BLOCKS: Record<string, string> = {
  "/de/impressum": KEY.imprint,
  "/en/imprint": KEY.imprint,
  "/de/datenschutz": KEY.privacy,
  "/en/privacy": KEY.privacy,
  "/de/nutzungsbedingungen": KEY.terms,
  "/en/terms": KEY.terms,
  "/de/feedback": KEY.feedback,
  "/en/feedback": KEY.feedback,
};

const decode = (html: string) =>
  html
    .replaceAll("&#x27;", "'")
    .replaceAll("&#39;", "'")
    .replaceAll("&quot;", '"')
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&amp;", "&");

const anchors = (html: string) =>
  [...html.matchAll(/<a\b[^>]*\bhref="([^"]*)"/g)].map((m) => m[1]);

/** The keys of the blocks that enclose each line of a template. */
function blockLines(html: string): { line: string; keys: string[] }[] {
  const open: string[] = [];
  const lines: { line: string; keys: string[] }[] = [];
  for (const line of html.split("\n")) {
    const start = line.match(/^<!--if:([A-Z_]+)-->$/);
    const end = line.match(/^<!--end:([A-Z_]+)-->$/);
    if (start) open.push(start[1]);
    else if (end) expect(open.pop()).toBe(end[1]);
    else lines.push({ line, keys: [...open] });
  }
  expect(open).toEqual([]);
  return lines;
}

describe("public page templates", () => {
  it("are the landing page, the three legal pages, the feedback pages, the help pages and the page on accessibility in both languages", () => {
    expect(templates.map((t) => t.file).sort()).toEqual(
      [
        "de/datenschutz.html",
        "de/impressum.html",
        "de/index.html",
        "de/nutzungsbedingungen.html",
        "en/imprint.html",
        "en/index.html",
        "en/privacy.html",
        "en/terms.html",
        ...FEEDBACK_FILES,
        ...HELP_FILES,
        ...ACCESSIBILITY_FILES,
      ].sort(),
    );
  });

  it.each(templates)(
    "$file states its language and loads only its own files",
    ({ file, html }) => {
      const isLanding = LANDING_FILES.includes(file);
      const scripts = html.match(/<script\b[^>]*>/gi) ?? [];
      expect(scripts).toEqual(
        isLanding
          ? [
              `<script src="${BUILT.earlyScript}">`,
              `<script type="module" src="${BUILT.landingScript}">`,
            ]
          : [],
      );
      // The scripts are empty elements: no inline code anywhere, and no
      // inline style, which the Content-Security-Policy would drop.
      expect(html.match(/<script\b[^>]*>[^<]/gi)).toBeNull();
      expect(html).not.toMatch(/\s(on[a-z]+|style)=/i);
      expect(html.startsWith("<!doctype html>\n")).toBe(true);
      expect(html).toContain(`<html lang="${file.slice(0, 2)}">`);
      const stylesheets = [
        ...html.matchAll(/<link rel="stylesheet" href="([^"]*)">/g),
      ].map((match) => match[1]);
      expect(stylesheets).toEqual([
        BUILT.themesCss,
        BUILT.publicCss,
        ...(isLanding ? [BUILT.landingCss] : []),
      ]);
      expect(html).not.toMatch(/gelabber-(if|fragment)/);
    },
  );

  it.each(templates)("$file links only to known places", ({ html }) => {
    for (const href of anchors(html)) {
      const known =
        PUBLIC_URLS.includes(href) ||
        href === "/" ||
        href === "/login" ||
        href === "/register" ||
        (href.startsWith("#") && html.includes(`id="${href.slice(1)}"`)) ||
        OUTSIDE.includes(href) ||
        /^(mailto:)?\{\{[A-Z_]+\}\}$/.test(href);
      expect(known, href).toBe(true);
    }
  });

  it.each(templates)(
    "$file keeps every optional part in its block",
    ({ file, html }) => {
      // The feedback pages are published only together, so they link each
      // other freely.
      const blocks = FEEDBACK_FILES.includes(file)
        ? Object.fromEntries(
            Object.entries(LEGAL_BLOCKS).filter(
              ([, key]) => key !== KEY.feedback,
            ),
          )
        : LEGAL_BLOCKS;
      const optional: Record<string, string> = {
        [KEY.publicUrl]: KEY.publicUrl,
        [KEY.operatorPhone]: KEY.operatorPhone,
      };
      for (const { line, keys } of blockLines(html)) {
        for (const [placeholder, block] of Object.entries(optional))
          if (line.includes(`{{${placeholder}}}`))
            expect(keys, `${placeholder} in ${line}`).toContain(block);
        // The language switch of a legal page links to the page itself.
        if (line.includes('hrefLang="')) continue;
        for (const href of anchors(line))
          if (blocks[href]) expect(keys, href).toContain(blocks[href]);
      }
    },
  );

  it.each(["de", "en"] as const)(
    "the %s landing page shows every text of its catalog",
    (locale) => {
      const html = decode(page(`${locale}/index.html`));
      const missing = Object.entries(landing[locale]).filter(
        ([, text]) =>
          typeof text === "string" &&
          // What a text leaves open is filled in on the page, and a link
          // stands between the parts around it.
          !text.split(/\{\w+\}|<\/?\w+>/).every((part) => html.includes(part)),
      );
      expect(missing).toEqual([]);
    },
  );

  it.each(["de", "en"] as const)(
    "the %s landing page offers the app to download and in the browser",
    (locale) => {
      const html = page(`${locale}/index.html`);
      const text = landing[locale];
      expect(html).toMatch(
        new RegExp(`<a[^>]*href="#download"[^>]*>${text["nav.download"]}</a>`),
      );
      const ending = html.slice(html.indexOf('class="lp-ending"'));
      for (const href of [
        WINDOWS_SETUP_URL,
        LINUX_TARBALL_URL,
        HOSTED.signUp,
        HOSTED.signIn,
      ])
        expect(anchors(ending)).toContain(href);
    },
  );

  it.each(["de", "en"] as const)(
    "the %s landing page names the source of every measured or foreign number",
    (locale) => {
      const html = page(`${locale}/index.html`);
      const notes = [...html.matchAll(/<li id="(note-[a-z]+)"/g)].map(
        ([, id]) => `#${id}`,
      );
      const marks = anchors(html).filter((href) => href.startsWith("#note-"));
      expect(notes.length).toBeGreaterThan(0);
      expect([...new Set(marks)].sort()).toEqual([...notes].sort());
    },
  );

  it.each(LANDING_FILES)("%s says how many themes it offers", (file) => {
    const themes = page(file).split('id="features"')[1] ?? "";
    const offered = themes.match(/data-theme-button=/g)?.length;
    expect(Number(/<h2>(\d+) /.exec(themes)?.[1])).toBe(offered);
  });

  it("marks the current language in the landing page's footer", () => {
    expect(page("de/index.html")).toMatch(
      /<a href="\/de\/"[^>]*aria-current="page"/,
    );
    expect(page("en/index.html")).toMatch(
      /<a href="\/en\/"[^>]*aria-current="page"/,
    );
    expect(page("en/index.html")).not.toMatch(
      /<a href="\/de\/"[^>]*aria-current/,
    );
  });

  it("links the languages for search engines, inside APP_PUBLIC_URL", () => {
    const origin = `{{${KEY.publicUrl}}}`;
    for (const locale of ["de", "en"] as const) {
      const html = page(`${locale}/index.html`);
      expect(html).toContain(
        `<link rel="canonical" href="${origin}/${locale}/">`,
      );
      expect(html).toContain(
        `<link rel="alternate" hreflang="de" href="${origin}/de/">`,
      );
      expect(html).toContain(
        `<link rel="alternate" hreflang="en" href="${origin}/en/">`,
      );
      expect(html).toContain(
        `<link rel="alternate" hreflang="x-default" href="${origin}/">`,
      );
    }
    const imprint = page("de/impressum.html");
    expect(imprint).toContain(
      `<link rel="alternate" hreflang="en" href="${origin}/en/imprint">`,
    );
    expect(imprint).toContain(
      `<link rel="canonical" href="${origin}/de/impressum">`,
    );
  });

  it("gives each legal page its own fragment slot and the other language's link", () => {
    for (const [file, name, other] of [
      ["de/impressum.html", "imprint", "/en/imprint"],
      ["de/datenschutz.html", "privacy", "/en/privacy"],
      ["de/nutzungsbedingungen.html", "terms", "/en/terms"],
      ["en/imprint.html", "imprint", "/de/impressum"],
      ["en/privacy.html", "privacy", "/de/datenschutz"],
      ["en/terms.html", "terms", "/de/nutzungsbedingungen"],
    ]) {
      const html = page(file);
      expect(html, file).toContain(`\n<!--gelabber:fragment ${name}-->\n`);
      expect(html, file).toContain(`lang="{{${KEY.fragmentLang}}}"`);
      expect(html, file).toContain(`<a href="${other}"`);
      expect(html, file).toMatch(/aria-current="page">[^<]+<\/a><\/li>/);
    }
  });

  it("writes the Impressum from the operator's values, without the design note", () => {
    const html = page("de/impressum.html");
    for (const key of [
      KEY.operatorName,
      KEY.operatorStreet,
      KEY.operatorCity,
      KEY.operatorEmail,
      KEY.contentResponsible,
      KEY.reportEmail,
    ])
      expect(html).toContain(`{{${key}}}`);
    expect(html).toContain("Angaben nach § 5 DDG.");
    expect(html).not.toContain("gelb markierten");
    expect(html).not.toContain("[");
    expect(page("de/datenschutz.html")).not.toContain(
      `{{${KEY.operatorName}}}`,
    );
  });
});

describe("feedback pages", () => {
  const form = (locale: "de" | "en") => page(`${locale}/feedback.html`);
  const attributes = (html: string, tag: string, name: string) =>
    html.match(new RegExp(`<${tag}\\b[^>]*\\bname="${name}"[^>]*>`))?.[0] ?? "";

  it.each(FEEDBACK_FILES)("%s is kept out of search engines", (file) => {
    const html = page(file);
    expect(html).toContain('<meta name="robots" content="noindex">');
    expect(html).not.toContain('hreflang="x-default"');
    expect(html).toContain('<header class="legal-top">');
    expect(html).toContain('<a href="/login">');
  });

  it("is noindex only there", () => {
    for (const { file, html } of templates)
      if (!FEEDBACK_FILES.includes(file))
        expect(html, file).not.toContain('name="robots"');
  });

  it.each(["de", "en"] as const)(
    "the %s form posts its five fields to the API",
    (locale) => {
      const html = form(locale);
      const forms = html.match(/<form\b[^>]*>/g) ?? [];
      expect(forms).toHaveLength(1);
      for (const attribute of [
        'method="post"',
        'action="/api/public/feedback"',
        'accept-charset="utf-8"',
      ])
        expect(forms[0]).toContain(attribute);
      expect(html).toContain(
        `<input type="hidden" name="lang" value="${locale}"/>`,
      );
      const kinds = [
        ...html.matchAll(/<input type="radio" name="kind"[^>]*>/g),
      ].map(([input]) => input);
      expect(
        kinds.map((input) => input.match(/value="([a-z]+)"/)?.[1]),
      ).toEqual(["idea", "problem", "praise"]);
      expect(kinds.map((input) => input.includes('checked=""'))).toEqual([
        true,
        false,
        false,
      ]);
      const text = attributes(html, "textarea", "text");
      expect(text).toContain('id="feedback-text"');
      expect(text).toContain("required");
      expect(text).toContain('maxLength="4000"');
      expect(text).toContain('aria-describedby="feedback-text-hint"');
      const email = attributes(html, "input", "email");
      expect(email).toContain('type="email"');
      expect(email).toContain("required");
      expect(email).toContain('maxLength="254"');
      expect(email).toContain('autoComplete="email"');
      expect(html).toContain('<label for="feedback-text">');
      expect(html).toContain('<label for="feedback-email">');
      expect(html).toContain('id="feedback-text-hint"');
      expect(html).toContain('id="feedback-email-hint"');
      expect(html).toContain('<button type="submit" class="public-button">');
      expect(decode(html)).toContain(publicPages[locale]["feedback.lead"]);
    },
  );

  it("hides the honeypot from people, not from bots", () => {
    const html = form("de");
    expect(html).toContain('<div class="feedback-hp" aria-hidden="true">');
    const website = attributes(html, "input", "website");
    expect(website).toContain('type="text"');
    expect(website).toContain('tabindex="-1"');
    expect(website).toContain('autoComplete="off"');
    expect(website).not.toContain("hidden");
    // public.css moves it off-screen (publicCss.test.mjs).
  });

  it("links the privacy page only while it is published", () => {
    for (const locale of ["de", "en"] as const) {
      const privacy = locale === "de" ? "/de/datenschutz" : "/en/privacy";
      const lines = blockLines(form(locale)).filter(({ line }) =>
        line.includes(`href="${privacy}"`),
      );
      expect(lines).toHaveLength(1);
      expect(lines[0].keys).toEqual([KEY.privacy]);
    }
  });

  it("links the form from the landing footer and the legal nav, inside PAGE_FEEDBACK", () => {
    for (const file of [
      "de/index.html",
      "en/index.html",
      "de/impressum.html",
      "en/terms.html",
    ]) {
      const href = `/${file.slice(0, 2)}/feedback`;
      const lines = blockLines(page(file)).filter(({ line }) =>
        line.includes(`href="${href}"`),
      );
      expect(lines, file).toHaveLength(1);
      expect(lines[0].keys, file).toEqual([KEY.feedback]);
    }
    expect(page("de/index.html")).toMatch(
      /<footer[\s\S]*href="\/de\/feedback"[\s\S]*<\/footer>/,
    );
    expect(page("de/datenschutz.html")).toMatch(
      /<nav class="legal-nav"[\s\S]*<li><a href="\/de\/feedback">Feedback<\/a><\/li>[\s\S]*<\/nav>/,
    );
  });

  it.each([
    ["de/feedback/gesendet.html", "sent", "/de/feedback"],
    ["en/feedback/sent.html", "sent", "/en/feedback"],
    ["de/feedback/abgelaufen.html", "expired", "/de/feedback"],
    ["en/feedback/expired.html", "expired", "/en/feedback"],
    ["de/feedback/fehler.html", "error", "/de/feedback"],
    ["en/feedback/error.html", "error", "/en/feedback"],
    ["de/feedback/danke.html", "thanks", null],
    ["en/feedback/thanks.html", "thanks", null],
  ] as const)("%s says what happened", (file, state, back) => {
    const locale = file.slice(0, 2) as "de" | "en";
    const html = decode(page(file));
    const texts = publicPages[locale];
    expect(html).toContain(`<h1>${texts[`feedback.${state}.title`]}</h1>`);
    expect(html).toContain(
      texts[`feedback.${state}.body`].replace(/<\/?link>/g, "").split(".")[0],
    );
    expect(html).not.toContain("<form");
    const links = anchors(html).filter((href) => href.includes("/feedback"));
    // The language switch goes to the same page in the other language.
    const other = links.filter((href) => !href.startsWith(`/${locale}/`));
    expect(other).toHaveLength(1);
    if (back) expect(links).toContain(back);
    else
      expect(links.filter((href) => href.startsWith(`/${locale}/`))).toEqual(
        [],
      );
  });

  it("switches the language to the same feedback page", () => {
    expect(page("de/feedback/gesendet.html")).toContain(
      '<a href="/en/feedback/sent" hrefLang="en" lang="en">',
    );
    expect(page("en/feedback.html")).toContain(
      '<a href="/de/feedback" hrefLang="de" lang="de">',
    );
  });
});

describe("help pages (GEL-206)", () => {
  it("lead from the list to the microphone, Go Live, invites and accessibility", () => {
    const links = (file: string) => {
      const html = page(file);
      return anchors(html.slice(html.indexOf("<main")));
    };
    expect(links("de/hilfe.html")).toEqual([
      "/de/hilfe/mikrofon",
      "/de/hilfe/live",
      "/de/hilfe/einladungen",
      "/de/barrierefreiheit",
    ]);
    expect(links("en/help.html")).toEqual([
      "/en/help/microphone",
      "/en/help/go-live",
      "/en/help/invites",
      "/en/accessibility",
    ]);
  });

  it.each([
    ["de/hilfe.html", "/en/help"],
    ["de/hilfe/mikrofon.html", "/en/help/microphone"],
    ["de/hilfe/live.html", "/en/help/go-live"],
    ["en/help/invites.html", "/de/hilfe/einladungen"],
  ])("%s switches the language to the same page", (file, other) => {
    expect(page(file)).toContain(`<a href="${other}" hrefLang=`);
  });

  // A label that is renamed in the app would leave these pages behind.
  it.each([...HELP_FILES, ...ACCESSIBILITY_FILES])(
    "%s names labels as the app shows them",
    (file) => {
      const locale = file.slice(0, 2) as "de" | "en";
      const labels = new Set(
        [
          settings,
          shell,
          voice,
          voiceSettings,
          servers,
          serverSettings,
          themes,
          chat,
        ].flatMap((catalog) => Object.values(catalog[locale])),
      );
      const html = decode(page(file));
      const named = [
        ...html
          .slice(html.indexOf("<main"))
          .matchAll(locale === "de" ? /„([^“]+)“/g : /“([^”]+)”/g),
      ].map(([, label]) => label);
      expect(named.length).toBeGreaterThan(0);
      expect(named.filter((label) => !labels.has(label))).toEqual([]);
    },
  );
});

describe("page on accessibility (GEL-255)", () => {
  it.each([
    ["de/barrierefreiheit.html", "de"],
    ["en/accessibility.html", "en"],
  ] as const)("%s says what the app does", (file, locale) => {
    const text = decode(page(file));
    setLocale(locale, { persist: false });
    try {
      const general = shortcutGroups(false)[0].shortcuts;
      const keysOf = (label: "help" | "switcher" | "search") =>
        general
          .find((row) => row.label === shell[locale][`shortcuts.${label}`])
          ?.keys.join("+");
      expect(text).toContain(`${keysOf("help")} `);
      expect(text).toContain(`${keysOf("switcher")} `);
      expect(text).toContain(`${keysOf("search")} `);
      const percent = (factor: number) => formatNumber(factor * 100);
      const range = (steps: readonly { factor: number }[]) =>
        `${percent(steps[0].factor)} ${locale === "de" ? "bis" : "to"} ${percent(steps.at(-1)!.factor)}`;
      expect(text).toContain(range(UI_SCALES));
      expect(text).toContain(range(MESSAGE_SCALES));
      expect(text).toContain(formatNumber(ALT_TEXT_MAX));
    } finally {
      setLocale("de", { persist: false });
    }
  });

  it("is linked from the footer and the legal pages on every instance", () => {
    for (const file of [
      "de/index.html",
      "en/index.html",
      "de/impressum.html",
      "en/terms.html",
    ]) {
      const href = file.startsWith("de/")
        ? "/de/barrierefreiheit"
        : "/en/accessibility";
      const lines = blockLines(page(file)).filter(({ line }) =>
        line.includes(`href="${href}"`),
      );
      expect(lines, file).toHaveLength(1);
      expect(lines[0].keys, file).toEqual([]);
    }
  });
});

describe("markerLines", () => {
  it("nests blocks and puts every marker on its own line", () => {
    expect(
      markerLines(
        '<p><gelabber-if data-key="A"><gelabber-if data-key="B">x</gelabber-if></gelabber-if><gelabber-fragment data-name="terms"></gelabber-fragment></p>',
      ),
    ).toBe(
      "<p>\n<!--if:A-->\n\n<!--if:B-->\nx\n<!--end:B-->\n\n<!--end:A-->\n\n<!--gelabber:fragment terms-->\n</p>",
    );
  });

  it("refuses a block it cannot match", () => {
    expect(() => markerLines("</gelabber-if>")).toThrow(/unmatched/);
  });
});
