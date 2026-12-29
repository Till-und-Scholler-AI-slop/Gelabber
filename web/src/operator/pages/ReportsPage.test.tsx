import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { translate } from "../../i18n/catalog.ts";
import { operator } from "../../i18n/catalogs/operator.ts";
import { reports } from "../../i18n/catalogs/reports.ts";
import { formatDate } from "../../i18n/format.ts";
import { setLocale } from "../../i18n/locale.ts";
import type { MenuEntry } from "../../components/rowMenuEntries.ts";
import type {
  AccountReport,
  ServerReportSnapshot,
  MessageReport,
  OperatorOverview,
  Report,
  ReportPage,
  ReportQuery,
  ServerReport,
} from "../types.ts";

const fixture = vi.hoisted(() => ({
  result: {} as { data?: unknown; isError?: boolean },
  overview: undefined as Partial<OperatorOverview> | undefined,
  queries: [] as unknown[],
  chips: [] as { options: { value: string; label: string }[] }[],
  menus: new Map<string, MenuEntry[]>(),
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
  useOperatorOverview: () => ({ data: fixture.overview }),
  useOperatorAction: () => ({ isPending: false, mutate: vi.fn() }),
}));
// Each row's menu, by its name, to choose entries from.
vi.mock("../parts.tsx", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../parts.tsx")>()),
  RowMenuButton: ({
    label,
    entries,
  }: {
    label: string;
    entries: MenuEntry[];
  }) => {
    fixture.menus.set(label, entries);
    return <button type="button" aria-label={label} />;
  },
}));
vi.mock("../../components/ui/ChipGroup.tsx", () => ({
  ChipGroup: (props: { options: { value: string; label: string }[] }) => {
    fixture.chips.push(props);
    return null;
  },
}));

import { ServerSnapshot, ReportsPage } from "./ReportsPage.tsx";
import { htmlText } from "../../html.testing.ts";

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
    member: false,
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
const exact = (iso: string) =>
  formatDate(iso, { dateStyle: "medium", timeStyle: "short" });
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
  fixture.overview = undefined;
  fixture.queries = [];
  fixture.chips = [];
  fixture.menus.clear();
  fixture.navigate.mockClear();
});
afterEach(() => setLocale("de", { persist: false }));

const render = (server?: string) =>
  renderToStaticMarkup(<ReportsPage server={server} />);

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

  // GEL-272; a report from before v0.33 has no forum, a picture's post no
  // title (GEL-276).
  it.each([
    ["the channel", { name: "allgemein" }, "Filmclub · #allgemein"],
    [
      "the forum and the post",
      { name: "Wer kommt?", forum_name: "hilfe" },
      "Filmclub · hilfe › Wer kommt?",
    ],
    [
      "the media channel",
      { name: "", forum_name: "fotos" },
      "Filmclub · fotos",
    ],
  ])("says that a message was in %s", (_, channel, place) => {
    fixture.result = {
      data: page([messageReport({ channel: { id: "c1", ...channel } })]),
    };
    expect(render()).toContain(`>Nachricht in ${place}</span>`);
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
            member: false,
          },
        }),
      ]),
    };
    const html = render();
    const body = htmlText(html);
    expect(body).toContain("Betrifft Grund Details Gemeldet von Wann Aktionen");
    expect(body).toContain(
      "Fi Filmclub Spam Lauter Werbelinks im Kanal #allgemein. Tom vor 5 Minuten",
    );
    expect(body).toContain(
      "Sp Spieleabend Gesperrt Sonstiges – keine Angabe Gelöschtes Konto",
    );
    const reported = /<time dateTime="([^"]+)" title="([^"]+)"/.exec(html);
    expect(reported?.[2]).toBe(exact(reported?.[1] ?? ""));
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
    const html = render();
    const body = htmlText(html);
    expect(html).toContain(`dateTime="${hourAgo}" title="${exact(hourAgo)}"`);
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
    const body = htmlText(render());
    for (const label of [
      "Spam",
      "Belästigung",
      "Sexuelle Inhalte",
      "Rechtswidrige Inhalte",
      "Sonstiges",
    ])
      expect(body).toContain(label);
    setLocale("en", { persist: false });
    const english = htmlText(render());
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
    const listing = (
      join_mode: "open" | "request",
      tag: Partial<ServerReportSnapshot> = {},
    ) =>
      htmlText(
        renderToStaticMarkup(
          <ServerSnapshot
            snapshot={{
              name: "Filmclub",
              icon_url: null,
              description: "Jeden Freitag ein Film.\nPopcorn mitbringen.",
              language: "de",
              join_mode,
              ...tag,
            }}
            reportedAt={at}
          />,
        ),
      );
    expect(listing("open")).toMatch(
      /^Verzeichniseintrag zur Zeit der Meldung \(03\.11\.2026, \d\d:05\) Name Filmclub Beschreibung Jeden Freitag ein Film\. Popcorn mitbringen\. Sprache Deutsch Beitritt Offen$/,
    );
    expect(listing("request")).toContain("Beitritt Auf Anfrage");
    // Reports from before server tags (GEL-98) say nothing of one.
    expect(listing("open", { tag: "FILM", tag_emoji: "🎬" })).toMatch(
      /Beitritt Offen Server-Tag 🎬 FILM$/,
    );
    // Nor of a topic before those (GEL-168).
    expect(listing("open", { topic: "music" })).toContain(
      "Sprache Deutsch Thema Musik Beitritt Offen",
    );
    expect(listing("open", { tag: null, tag_emoji: null })).toMatch(
      /Beitritt Offen$/,
    );
    setLocale("en", { persist: false });
    expect(listing("request")).toMatch(
      /^Directory listing at the time of the report \(3 Nov 2026, \d\d:05\) Name Filmclub Description .* Language German Joining On request$/,
    );
  });

  it("shows what a server without a listing showed (GEL-130)", async () => {
    const snapshot: ServerReportSnapshot = {
      name: "Filmclub",
      icon_url: null,
      banner_url: "/api/server-banners/s1/b",
      description: "Jeden Freitag ein Film.",
    };
    const html = renderToStaticMarkup(
      <ServerSnapshot snapshot={snapshot} reportedAt="2026-12-20T10:00:00Z" />,
    );
    expect(htmlText(html)).toMatch(
      /^Angaben des Servers zur Zeit der Meldung \(.+\) Name Filmclub Beschreibung Jeden Freitag ein Film\. Banner \/api\/server-banners\/s1\/b$/,
    );
    expect(html).toContain('href="/api/server-banners/s1/b"');
    fixture.result = { data: page([report({ snapshot })]) };
    expect(render()).toContain("Angaben des Servers anzeigen");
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
    const body = htmlText(html);
    expect(body).toMatch(
      /B Bea Nachricht in Filmclub · #allgemein Belästigung – keine Angabe Nachricht zur Zeit der Meldung \(.+\) Gesendet 03\.11\.2026, \d\d:05 \(bearbeitet\) Text Du bist so dumm\. Anhänge beweis\.png, notiz\.txt Zur Unterhaltung Tom/,
    );
    expect(html).toContain(`title="${exact("2026-11-03T18:07:00Z")}"`);
    expect(body).toMatch(
      /Nachricht zur Zeit der Meldung \(\d\d\.\d\d\.\d{4}, \d\d:\d\d\)/,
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
    const body = htmlText(render());
    expect(body).toMatch(
      /B Bea Profil Spam – keine Angabe Profil zur Zeit der Meldung \(\d\d\.\d\d\.\d{4}, \d\d:\d\d\) Pronomen sie\/ihr Status – keine Angabe Über mich Billige Uhren unter uhren\.example Tom/,
    );
    setLocale("en", { persist: false });
    expect(htmlText(render())).toMatch(
      /Bea Profile Spam .* Profile at the time of the report \(.+\) Pronouns sie\/ihr Status .* About me Billige Uhren/,
    );
  });

  it("shows what a person had set in the server they were reported from (GEL-94)", () => {
    const row = accountReport();
    row.snapshot.server_profile = {
      server: { id: "s1", name: "Filmclub" },
      nickname: "Uhren-Bea",
      avatar_url: null,
      banner_url: "/api/server-banners/s1/bea/f",
      bio: "Schreibt mir privat",
      pronouns: null,
    };
    fixture.result = { data: page([row]) };
    expect(htmlText(render())).toMatch(
      /Billige Uhren unter uhren\.example Serverprofil in Filmclub Spitzname Uhren-Bea Banner Eigenes Bild Über mich Schreibt mir privat Tom/,
    );
  });

  it("shows one server's reports, named, until the filter is removed", () => {
    fixture.result = { data: page([report()]) };
    const html = render("s1");
    expect(fixture.queries.at(-1)).toEqual({
      status: "open",
      server: "s1",
      offset: undefined,
    });
    expect(html).toContain(
      '<span class="operator-filter">Server: Filmclub<button type="button" aria-label="Filter „Server: Filmclub“ entfernen"',
    );
    // Nothing of it on screen yet: the filter still says it is on.
    fixture.result = { data: page([]) };
    expect(htmlText(render("s1"))).toContain("Nur ein Server");
    expect(render()).not.toContain("operator-filter");
    expect(fixture.queries.at(-1)).toEqual({
      status: "open",
      offset: undefined,
    });
  });

  it("opens the server for a member, its listing when listed, else neither", () => {
    const server = (id: string, overrides: Partial<ServerReport["server"]>) =>
      report({
        id,
        server: { ...report().server, id, name: id, ...overrides },
      });
    fixture.result = {
      data: page([
        server("Mitglied", { member: true }),
        server("Gelistet", { directory: "listed" }),
        server("Gesperrt", { directory: "listed", blocked: true }),
        server("Privat", {}),
      ]),
    };
    render();
    const openServer = (name: string) =>
      fixture.menus
        .get(`Aktionen für die Meldung zu ${name}`)
        ?.find(
          (entry) => entry.kind === "item" && entry.label === "Server öffnen",
        );
    for (const [name, href] of [
      ["Mitglied", "/s/Mitglied"],
      ["Gelistet", "/discover?q=Gelistet"],
    ]) {
      const entry = openServer(name);
      if (entry?.kind !== "item") throw new Error(`no Server öffnen: ${name}`);
      entry.onSelect();
      expect(fixture.navigate).toHaveBeenLastCalledWith({ href });
    }
    expect(openServer("Gesperrt")).toBeUndefined();
    expect(openServer("Privat")).toBeUndefined();
  });

  it("offers the report mail where the instance sends mail", () => {
    fixture.result = { data: page([]) };
    const overview = {
      registration: "open",
      mail: true,
      mail_failing: false,
      open_reports: 0,
      open_feedback: 0,
      report_mail: true,
      profile_badge: false,
      warnings: [],
    } satisfies OperatorOverview;
    fixture.overview = overview;
    expect(render()).toMatch(
      /Mich per Mail über neue Meldungen informieren<small>.*<\/small><\/span><input type="checkbox" role="switch" class="ui-switch" checked=""/,
    );
    fixture.overview = { ...overview, report_mail: false };
    expect(render()).not.toMatch(/role="switch"[^>]*checked/);
    fixture.overview = { ...overview, mail: false };
    expect(render()).not.toContain('role="switch"');
  });

  it("has a load error", () => {
    fixture.result = { isError: true };
    const html = render();
    expect(html).toContain('role="alert"');
    expect(html).toContain("Die Meldungen konnten nicht geladen werden.");
  });
});
