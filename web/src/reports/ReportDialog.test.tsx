import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { ReportDialog } from "./ReportDialog.tsx";
import type { ReportTarget, ReportTo } from "./types.ts";
import { htmlText } from "../html.testing.ts";

afterEach(() => setLocale("de", { persist: false }));

const dialog = (target: ReportTarget | null) =>
  renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <ReportDialog target={target} onClose={vi.fn()} />
    </QueryClientProvider>,
  );
const message = (to: readonly ReportTo[]): ReportTarget => ({
  kind: "message",
  id: "m1",
  author: { id: "bea", name: "Bea" },
  excerpt: "Kauft billige Uhren!",
  to,
});
const server: ReportTarget = { kind: "server", id: "s1", name: "Filmclub" };

describe("the report dialog", () => {
  it("offers the five reasons, details and Melden", () => {
    const html = dialog(server);
    expect(htmlText(html)).toContain("Server melden");
    expect(htmlText(html)).toContain("Filmclub");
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
    expect(html).toMatch(/<button[^>]*type="submit"[^>]*>[^<]*Melden/);
  });

  it("names a message by its author and shows it, and a person by name", () => {
    const text = htmlText(dialog(message(["operator"])));
    expect(text).toContain("Nachricht melden");
    expect(text).toContain("Bea");
    expect(text).toContain("Kauft billige Uhren!");
    const account = htmlText(
      dialog({ kind: "account", id: "bea", name: "Bea" }),
    );
    expect(account).toContain("Bea");
    expect(account).not.toContain("Kauft billige Uhren!");
  });

  it("asks who should see a message only where there is a choice (GEL-136)", () => {
    const targets = (html: string) =>
      [...html.matchAll(/value="(moderators|operator)"/g)].map((m) => m[1]);
    const asked = dialog(message(["moderators", "operator"]));
    expect(targets(asked)).toEqual(["moderators", "operator"]);
    // The moderators are nearer, so they are chosen.
    expect(asked).toMatch(
      /<input[^>]*(checked=""[^>]*value="moderators"|value="moderators"[^>]*checked="")/,
    );
    expect(targets(dialog(message(["operator"])))).toEqual([]);
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    const html = htmlText(dialog(server));
    expect(html).toContain("Report server");
    expect(html).toContain("Harassment");
    expect(html).toContain("Other");
    expect(html).toContain("Report");
  });
});
