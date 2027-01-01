import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const fixture = vi.hoisted(() => ({
  params: { area: "appearance" },
  feedback: undefined as { enabled: boolean; unread: number } | undefined,
  narrow: false,
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
  Navigate: () => null,
  useCanGoBack: () => false,
  useLocation: () => undefined,
  useNavigate: () => vi.fn(),
  useParams: () => fixture.params,
  useRouter: () => ({}),
}));
vi.mock("../components/useMediaQuery.ts", () => ({
  useMediaQuery: () => fixture.narrow,
}));
// The pages' own content has its own tests; here only the frame counts.
vi.mock("./settingsAreaPart.ts", () => ({
  SettingsAreaPart: { Component: () => <p>Inhalt</p> },
}));
vi.mock("../components/UserPanel.tsx", () => ({ UserPanel: () => null }));
vi.mock("../feedback/queries.ts", () => ({
  useFeedbackStatus: () => ({ data: fixture.feedback }),
}));

import { setLocale } from "../i18n/locale.ts";
import {
  SettingsListPage,
  SettingsSidebar,
  UserSettingsPage,
} from "./UserSettingsPage.tsx";

const page = () => renderToStaticMarkup(<UserSettingsPage />);

const sidebar = () => renderToStaticMarkup(<SettingsSidebar />);
/** The headings and the pages of the list, in order. */
const listed = (html: string) =>
  [...html.matchAll(/<h2[^>]*>([^<]*)<|<a [^>]*><span>([^<]*)</g)].map(
    ([, group, area]) => group ?? area,
  );

describe("user settings page", () => {
  beforeEach(() => {
    fixture.params = { area: "appearance" };
    fixture.feedback = undefined;
    fixture.narrow = false;
  });
  afterEach(() => setLocale("de", { persist: false }));

  it("offers a way out at the end of the header", () => {
    const close = /<\/h1>(<button[^>]*>)/.exec(page())?.[1];
    expect(close).toContain('aria-label="Einstellungen schließen"');
    expect(close).toContain('aria-keyshortcuts="Escape"');
  });

  it("the phone's list screen has the same way out", () => {
    fixture.narrow = true;
    const list = renderToStaticMarkup(<SettingsListPage />);
    expect(list).toContain('aria-label="Einstellungen schließen"');
    expect(list).toContain(">Darstellung<");
    const area = page();
    expect(area).toContain('aria-label="Alle Einstellungen"');
    expect(area).toContain('aria-label="Einstellungen schließen"');
  });

  it("titles the page with a heading that takes focus", () => {
    // Focus moves here whenever the page changes.
    expect(page()).toContain(
      '<h1 id="settings-area-heading" tabindex="-1">Darstellung</h1>',
    );
    fixture.params = { area: "media" };
    expect(page()).toContain('tabindex="-1">Ton &amp; Video</h1>');
  });

  it("leads back from a page behind another, on every width", () => {
    fixture.params = { area: "themes" };
    expect(page()).toContain('aria-label="Zurück zu Darstellung"');
    fixture.narrow = true;
    expect(page()).toContain('aria-label="Zurück zu Darstellung"');
  });

  it("lists the pages in two groups", () => {
    expect(listed(sidebar())).toEqual([
      "Konto",
      "Profil",
      "Anmeldung &amp; Sicherheit",
      "Privatsphäre",
      "App",
      "Benachrichtigungen",
      "Ton &amp; Video",
      "Darstellung",
      "Tastenkürzel",
      "App &amp; Hilfe",
    ]);
  });

  it("speaks English when the interface does", () => {
    setLocale("en", { persist: false });
    expect(page()).toContain('aria-label="Close settings"');
    expect(page()).toContain('tabindex="-1">Appearance</h1>');
    expect(listed(sidebar())).toContain("Notifications");
  });

  it("puts a dot on App & Hilfe while a reply to feedback is unread", () => {
    fixture.feedback = { enabled: true, unread: 2 };
    const html = sidebar();
    expect(html).toMatch(
      /<span>App &amp; Hilfe<\/span><span class="sr-only">, neue Antwort<\/span><span class="unread-dot" aria-hidden="true"><\/span>/,
    );
    expect(html.match(/unread-dot/g)).toHaveLength(1);
    // Nothing to say on an instance that takes none.
    fixture.feedback = { enabled: false, unread: 2 };
    expect(sidebar()).not.toContain("unread-dot");
  });
});
