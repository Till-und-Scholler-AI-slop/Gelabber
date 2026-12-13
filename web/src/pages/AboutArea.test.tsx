import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

// Only the hash of the notice's link is read; no router in this test.
vi.mock("@tanstack/react-router", () => ({ useLocation: () => false }));

import { setLocale } from "../i18n/locale.ts";
import { NO_PUBLIC_PAGES, type PublicPages } from "../public/pages.ts";
import { APP_VERSION } from "../version.ts";
import { entriesUpTo, WHATS_NEW } from "../whatsNew/whatsNew.ts";
import { AboutArea } from "./AboutArea.tsx";

const PUBLISHED: PublicPages = {
  landing: false,
  legal: {
    imprint: { de: "/de/impressum", en: "/en/imprint" },
    terms: { en: "/en/terms" },
  },
};

function area(pages: PublicPages = PUBLISHED) {
  const client = new QueryClient();
  client.setQueryData(["instance", "public-pages"], pages);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <AboutArea
        agent="Mozilla/5.0 (Windows NT 10.0)"
        instance="https://gelabber.example"
      />
    </QueryClientProvider>,
  );
}

describe("the About area", () => {
  it("shows version, platform and the instance address", () => {
    const html = area();
    for (const text of [
      `>${APP_VERSION}<`,
      ">Web · Windows<",
      ">https://gelabber.example<",
      ">Version kopieren<",
    ])
      expect(html).toContain(text);
  });

  it("links the legal pages the instance published, in the interface language", () => {
    const html = area();
    expect(html).toMatch(/<a href="\/de\/impressum"[^>]*>Impressum<\/a>/);
    // Only in English: the other language rather than no link.
    expect(html).toMatch(/<a href="\/en\/terms"[^>]*>Nutzungsbedingungen<\/a>/);
    expect(html.indexOf(">Impressum<")).toBeLessThan(
      html.indexOf(">Nutzungsbedingungen<"),
    );
    expect(html).not.toContain(">Datenschutz<");
    expect(html).not.toContain("Diese Instanz hat kein Impressum");
  });

  it("says so when the instance published none", () => {
    const html = area(NO_PUBLIC_PAGES);
    expect(html).toContain("Diese Instanz hat kein Impressum");
    expect(html).not.toContain('aria-label="Rechtliches"');
  });

  it("links licences and release notes, each in a new tab", () => {
    const html = area();
    expect(html).toContain('href="/audio/DEEPFILTERNET-LICENSE.txt"');
    expect(html).toContain(
      `href="https://github.com/Till-und-Scholler-AI-slop/Gelabber/releases/tag/v${APP_VERSION}"`,
    );
    // In this tab, a link would end a running call.
    const links = html.match(/<a [^>]*>/g) ?? [];
    expect(links.length).toBeGreaterThan(0);
    for (const link of links) {
      expect(link).toContain('target="_blank"');
      expect(link).toContain('rel="noreferrer"');
    }
  });

  it("lists what is new in this version, in the interface language", () => {
    const [newest] = entriesUpTo(WHATS_NEW, APP_VERSION);
    if (!newest) throw new Error("notes.json has no entry for this version");
    const escaped = (text: string) => renderToStaticMarkup(<>{text}</>);
    const german = area();
    expect(german).toContain('id="whats-new"');
    expect(german).toContain(">Was ist neu<");
    expect(german).toContain(`>Version ${newest.version}<`);
    expect(german).toContain(escaped(newest.de));
    expect(german).not.toContain(escaped(newest.en));
    setLocale("en", { persist: false });
    try {
      const english = area();
      expect(english).toContain(">What&#x27;s new<");
      expect(english).toContain(escaped(newest.en));
      expect(english).not.toContain(escaped(newest.de));
    } finally {
      setLocale("de", { persist: false });
    }
  });

  it("speaks English when the interface does", () => {
    setLocale("en", { persist: false });
    try {
      const html = area();
      for (const text of [
        "This app",
        "Copy version",
        "Third-party licences",
        'href="/en/imprint"',
      ])
        expect(html).toContain(text);
    } finally {
      setLocale("de", { persist: false });
    }
  });
});
