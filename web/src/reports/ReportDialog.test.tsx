import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { ReportDialog } from "./ReportDialog.tsx";
import type { ReportTarget } from "./types.ts";
import { htmlText } from "../html.testing.ts";

afterEach(() => setLocale("de", { persist: false }));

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
    expect(htmlText(html)).toContain("Server melden");
    expect(htmlText(html)).toContain("Meldung zu Filmclub.");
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
      expect(htmlText(html)).toContain(label);
    // No reason is chosen for the reporter.
    expect(html).not.toContain("checked");
    expect(html).toContain("<textarea");
    expect(html).toContain('maxLength="1000"');
    expect(htmlText(html)).toContain("Bei „Sonstiges“ nötig.");
    expect(html).toMatch(/<button[^>]*type="submit"[^>]*>[^<]*Melden/);
  });

  it("names a message by its author and a person by name", () => {
    const message = htmlText(
      dialog({
        kind: "message",
        id: "m1",
        author: { id: "bea", name: "Bea" },
      }),
    );
    expect(message).toContain("Nachricht melden");
    expect(message).toContain("Meldung zur Nachricht von Bea.");
    expect(message).toContain("auch wenn sie später geändert oder gelöscht");
    const account = htmlText(
      dialog({ kind: "account", id: "bea", name: "Bea" }),
    );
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
    const html = htmlText(dialog(flag));
    expect(html).toContain("An Moderation melden");
    expect(html).toContain(
      "Die Moderation dieses Servers sieht die Meldung, nicht der Betreiber.",
    );
    expect(html).toContain("Bea Kauft billige Uhren!");
    expect(html).not.toContain("Betreiber sieht");
    setLocale("en", { persist: false });
    expect(htmlText(dialog(flag))).toContain(
      "This server’s moderators see this, not the operator.",
    );
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    const html = htmlText(dialog(server));
    expect(html).toContain("Report server");
    expect(html).toContain("Harassment");
    expect(html).toContain("Other");
    expect(html).toContain("Report");
    expect(
      htmlText(dialog({ kind: "account", id: "bea", name: "Bea" })),
    ).toContain("Report Bea");
  });
});
