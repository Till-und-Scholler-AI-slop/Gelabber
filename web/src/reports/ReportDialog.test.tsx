import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { ReportDialog } from "./ReportDialog.tsx";
import type { ReportTarget } from "./types.ts";

afterEach(() => setLocale("de", { persist: false }));

const text = (html: string) =>
  html
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
const dialog = (target: ReportTarget | null) =>
  renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <ReportDialog target={target} onClose={vi.fn()} />
    </QueryClientProvider>,
  );
const server: ReportTarget = { kind: "server", id: "s1", name: "Filmclub" };

describe("the report dialog", () => {
  it("offers the five reasons, details and Melden", () => {
    const html = dialog(server);
    expect(text(html)).toContain("Server melden");
    expect(text(html)).toContain("Meldung zu Filmclub.");
    expect(
      [...html.matchAll(/type="radio"[^>]*value="(\w+)"/g)].map((m) => m[1]),
    ).toEqual(["spam", "harassment", "sexual", "illegal", "other"]);
    for (const label of [
      "Spam",
      "Belästigung",
      "Sexuelle Inhalte",
      "Rechtswidrige Inhalte",
      "Sonstiges",
    ])
      expect(text(html)).toContain(label);
    // No reason is chosen for the reporter.
    expect(html).not.toContain("checked");
    expect(html).toContain("<textarea");
    expect(html).toContain('maxLength="1000"');
    expect(text(html)).toContain("Bei „Sonstiges“ nötig.");
    expect(html).toMatch(/<button[^>]*type="submit"[^>]*>[^<]*Melden/);
  });

  it("names a message by its author and a person by name", () => {
    const message = text(
      dialog({
        kind: "message",
        id: "m1",
        author: { id: "bea", name: "Bea" },
      }),
    );
    expect(message).toContain("Nachricht melden");
    expect(message).toContain("Meldung zur Nachricht von Bea.");
    expect(message).toContain("auch wenn sie später geändert oder gelöscht");
    const account = text(dialog({ kind: "account", id: "bea", name: "Bea" }));
    expect(account).toContain("Bea melden");
    expect(account).toContain("Er sieht das Profil so, wie es jetzt ist.");
  });

  it("flags a message to the moderators, showing it (GEL-136)", () => {
    const flag: ReportTarget = {
      kind: "flag",
      id: "m1",
      author: { id: "bea", name: "Bea" },
      excerpt: "Kauft billige Uhren!",
    };
    const html = text(dialog(flag));
    expect(html).toContain("An Moderation melden");
    expect(html).toContain(
      "Die Moderation dieses Servers sieht die Meldung, nicht der Betreiber.",
    );
    expect(html).toContain("Bea Kauft billige Uhren!");
    expect(html).not.toContain("Betreiber sieht");
    setLocale("en", { persist: false });
    expect(text(dialog(flag))).toContain(
      "This server’s moderators see this, not the operator.",
    );
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    const html = text(dialog(server));
    expect(html).toContain("Report server");
    expect(html).toContain("Harassment");
    expect(html).toContain("Other");
    expect(html).toContain("Report");
    expect(text(dialog({ kind: "account", id: "bea", name: "Bea" }))).toContain(
      "Report Bea",
    );
  });

  it("is closed without a target", () => {
    expect(dialog(null)).not.toContain("melden");
  });
});
