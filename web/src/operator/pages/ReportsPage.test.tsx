import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { translate } from "../../i18n/catalog.ts";
import { operator } from "../../i18n/catalogs/operator.ts";
import { reports } from "../../i18n/catalogs/reports.ts";
import { setLocale } from "../../i18n/locale.ts";
import type {
  AccountReport,
  MessageReport,
  Report,
  ReportPage,
  ReportQuery,
  ServerReport,
} from "../types.ts";

const fixture = vi.hoisted(() => ({
  result: {} as { data?: unknown; isError?: boolean },
  queries: [] as unknown[],
  chips: [] as { options: { value: string; label: string }[] }[],
  navigate: vi.fn(),
}));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => fixture.navigate,
}));
vi.mock("@tanstack/react-query", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-query")>()),
  useQueryClient: () => ({}),
}));
vi.mock("../../dms/queries.ts", () => ({
  findCachedDm: () => undefined,
  useOpenDm: () => ({ mutate: vi.fn() }),
}));
vi.mock("../../auth/store.ts", () => ({
  useSession: (select: (state: unknown) => unknown) =>
    select({ user: { id: "lena" }, operator: true }),
}));
vi.mock("../queries.ts", () => ({
  useOperatorReports: (query: ReportQuery) => {
    fixture.queries.push(query);
    return { refetch: vi.fn(), ...fixture.result };
  },
  useOperatorRefresh: () => vi.fn(),
}));
vi.mock("../../components/ui/ChipGroup.tsx", () => ({
  ChipGroup: (props: { options: { value: string; label: string }[] }) => {
    fixture.chips.push(props);
    return null;
  },
}));

import { conversationPath } from "../format.ts";
import { ListingSnapshot, ReportsPage } from "./ReportsPage.tsx";

const report = (overrides: Partial<ServerReport> = {}): ServerReport => ({
  id: "r1",
  kind: "server",
  target_id: "s1",
  server: {
    id: "s1",
    name: "Filmclub",
    icon_url: null,
    blocked: false,
    directory: "off",
  },
  reporter: { id: "tom", name: "Tom" },
  reason: "spam",
  details: "Lauter Werbelinks im Kanal #allgemein.",
  status: "open",
  created_at: new Date(Date.now() - 5 * 60_000).toISOString(),
  resolved_at: null,
  resolved_by: null,
  resolution_note: null,
  snapshot: null,
  ...overrides,
});
const messageReport = (
  snapshot: Partial<MessageReport["snapshot"]> = {},
): MessageReport => ({
  ...report({ id: "r3", reason: "harassment", details: "" }),
  kind: "message",
  target_id: "m1",
  server: null,
  snapshot: {
    message_id: "m1",
    author: { id: "bea", name: "Bea", avatar_url: null },
    content: "Du bist so dumm.",
    attachments: ["beweis.png", "notiz.txt"],
    created_at: "2026-11-03T18:05:00Z",
    edited_at: null,
    server: { id: "s1", name: "Filmclub" },
    channel: { id: "c1", name: "allgemein" },
    ...snapshot,
  },
});
const accountReport = (): AccountReport => ({
  ...report({ id: "r4", reason: "spam", details: "" }),
  kind: "account",
  target_id: "bea",
  server: null,
  snapshot: {
    id: "bea",
    name: "Bea",
    avatar_url: null,
    bio: "Billige Uhren unter uhren.example",
    pronouns: "sie/ihr",
    status_text: null,
  },
});
const page = (reports: Report[]) =>
  ({ reports, total: reports.length }) satisfies ReportPage;

beforeEach(() => {
  fixture.result = {};
  fixture.queries = [];
  fixture.chips = [];
  fixture.navigate.mockClear();
});
afterEach(() => setLocale("de", { persist: false }));

const render = () => renderToStaticMarkup(<ReportsPage />);
const text = (html: string) =>
  html
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();

describe("Meldungen page", () => {
  it("lists open reports first, with Offen and Erledigt", () => {
    fixture.result = { data: page([]) };
    const html = render();
    expect(html).toContain(">Meldungen</h1>");
    expect(fixture.queries.at(-1)).toEqual({
      status: "open",
      offset: undefined,
    });
    expect(fixture.chips[0]?.options).toEqual([
      { value: "open", label: "Offen" },
      { value: "closed", label: "Erledigt" },
    ]);
    expect(html).toContain("Keine offenen Meldungen.");
  });

  it("draws server, reason, details, reporter and time", () => {
    fixture.result = {
      data: page([
        report(),
        report({
          id: "r2",
          reason: "other",
          reporter: null,
          details: "",
          server: {
            id: "s2",
            name: "Spieleabend",
            icon_url: null,
            blocked: true,
            directory: "off",
          },
        }),
      ]),
    };
    const html = render();
    const body = text(html);
    expect(body).toContain("Betrifft Grund Details Gemeldet von Wann Aktionen");
    expect(body).toContain(
      "Fi Filmclub Spam Lauter Werbelinks im Kanal #allgemein. Tom vor 5 Minuten",
    );
    expect(body).toContain(
      "Sp Spieleabend Gesperrt Sonstiges – keine Angabe Gelöschtes Konto",
    );
    expect(html).toContain('aria-label="Aktionen für die Meldung zu Filmclub"');
    expect(html).toContain('data-label="Gemeldet von"');
    expect(html).toContain('class="operator-details"');
  });

  it("shows how a closed report was closed", () => {
    const hourAgo = new Date(Date.now() - 60 * 60_000).toISOString();
    fixture.result = {
      data: page([
        report({
          status: "dismissed",
          resolved_at: hourAgo,
          resolved_by: { id: "lena", name: "Lena" },
          resolution_note: "Geklärt mit der Inhaberin",
        }),
        report({ id: "r2", status: "actioned", resolved_at: hourAgo }),
      ]),
    };
    const body = text(render());
    expect(body).toContain(
      "vor 5 Minuten Ohne Folgen Lena · vor 1 Stunde Geklärt mit der Inhaberin",
    );
    expect(body).toContain(
      "vor 5 Minuten Maßnahme Gelöschtes Konto · vor 1 Stunde",
    );
  });

  it("names every reason in both languages", () => {
    const reasons = ["spam", "harassment", "sexual", "illegal", "other"];
    fixture.result = {
      data: page(
        reasons.map((reason, index) =>
          report({ id: `r${index}`, reason: reason as Report["reason"] }),
        ),
      ),
    };
    const body = text(render());
    for (const label of [
      "Spam",
      "Belästigung",
      "Sexuelle Inhalte",
      "Rechtswidrige Inhalte",
      "Sonstiges",
    ])
      expect(body).toContain(label);
    setLocale("en", { persist: false });
    const english = text(render());
    for (const label of [
      "Harassment",
      "Sexual content",
      "Illegal content",
      "Other",
      "Reported by",
    ])
      expect(english).toContain(label);
  });

  it("names the reasons as the report dialog does", () => {
    const reasons = [
      "spam",
      "harassment",
      "sexual",
      "illegal",
      "other",
    ] as const satisfies readonly Report["reason"][];
    for (const locale of ["de", "en"] as const) {
      setLocale(locale, { persist: false });
      for (const reason of reasons)
        expect(translate(operator, `reports.reason.${reason}`)).toBe(
          translate(reports, `reasons.${reason}`),
        );
    }
  });

  it("offers the reported listing only on reports that have one", () => {
    const snapshot = {
      name: "Filmclub",
      icon_url: null,
      description: "Jeden Freitag ein Film.",
      language: "de",
      join_mode: "open",
    } as const;
    fixture.result = {
      data: page([report({ snapshot }), report({ id: "r2" })]),
    };
    const html = render();
    expect(html.match(/Eintrag im Verzeichnis anzeigen/g)).toHaveLength(1);
    expect(html).toContain(
      'class="operator-more operator-snapshot-toggle" aria-expanded="false"',
    );
    // Closed until asked for, like long details.
    expect(html).not.toContain('operator-snapshot"');
    expect(html).not.toContain("Jeden Freitag ein Film.");
  });

  it("shows the listing as it was when reported", () => {
    const at = "2026-11-03T18:05:00Z";
    const listing = (join_mode: "open" | "request") =>
      text(
        renderToStaticMarkup(
          <ListingSnapshot
            snapshot={{
              name: "Filmclub",
              icon_url: null,
              description: "Jeden Freitag ein Film.\nPopcorn mitbringen.",
              language: "de",
              join_mode,
            }}
            reportedAt={at}
          />,
        ),
      );
    expect(listing("open")).toMatch(
      /^Verzeichniseintrag zur Zeit der Meldung \(03\.11\.2026, \d\d:05\) Name Filmclub Beschreibung Jeden Freitag ein Film\. Popcorn mitbringen\. Sprache Deutsch Beitritt Offen$/,
    );
    expect(listing("request")).toContain("Beitritt Auf Anfrage");
    setLocale("en", { persist: false });
    expect(listing("request")).toMatch(
      /^Directory listing at the time of the report \(3 Nov 2026, \d\d:05\) Name Filmclub Description .* Language German Joining On request$/,
    );
  });

  it("shows a reported message as it was, where it was, and the way there", () => {
    fixture.result = {
      data: page([
        messageReport({ edited_at: "2026-11-03T18:07:00Z" }),
        messageReport({
          server: null,
          channel: { id: "d1", name: null },
          attachments: [],
        }),
      ]),
    };
    const html = render();
    const body = text(html);
    expect(body).toMatch(
      /B Bea Nachricht in Filmclub · #allgemein Belästigung – keine Angabe Nachricht zur Zeit der Meldung \(.+\) Gesendet 03\.11\.2026, \d\d:05 \(bearbeitet\) Text Du bist so dumm\. Anhänge beweis\.png, notiz\.txt Zur Unterhaltung Tom/,
    );
    expect(body).toContain("B Bea Nachricht in einer Direktnachricht");
    expect(html).toContain('href="/s/s1/c/c1?m=m1"');
    expect(html).toContain('href="/d/d1?m=m1"');
    expect(html).toContain('aria-label="Aktionen für die Meldung zu Bea"');
    // Not hidden behind a toggle, as a listing is: it is the evidence.
    expect(html).not.toContain("Eintrag im Verzeichnis anzeigen");
  });

  it("shows a reported profile as it was", () => {
    fixture.result = { data: page([accountReport()]) };
    const body = text(render());
    expect(body).toMatch(
      /B Bea Profil Spam – keine Angabe Profil zur Zeit der Meldung \(.+\) Pronomen sie\/ihr Status – keine Angabe Über mich Billige Uhren unter uhren\.example Tom/,
    );
    setLocale("en", { persist: false });
    expect(text(render())).toMatch(
      /Bea Profile Spam .* Profile at the time of the report \(.+\) Pronouns sie\/ihr Status .* About me Billige Uhren/,
    );
  });

  it("links a message in a channel and in a DM to its conversation", () => {
    const { snapshot } = messageReport();
    expect(conversationPath(snapshot)).toBe("/s/s1/c/c1?m=m1");
    expect(
      conversationPath({
        ...snapshot,
        server: null,
        channel: { id: "d1", name: null },
      }),
    ).toBe("/d/d1?m=m1");
  });

  it("has a load error", () => {
    fixture.result = { isError: true };
    const html = render();
    expect(html).toContain('role="alert"');
    expect(html).toContain("Die Meldungen konnten nicht geladen werden.");
  });
});
