import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { Measure } from "../components/measure.ts";
import { formatDate } from "../i18n/format.ts";
import { setLocale } from "../i18n/locale.ts";
import type { Server } from "./types.ts";

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => () => Promise.resolve(),
}));
vi.mock("../auth/session.ts", () => ({
  useSession: (select: (state: unknown) => unknown) =>
    select({ user: { id: "me", name: "Lena" } }),
}));

import { BlockedServerNotice } from "./BlockedServerNotice.tsx";

const server = (
  role: Server["role"],
  block: Measure | null = null,
): Server => ({
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  banner_url: null,
  description: "",
  role_choice: false,
  join_approval: false,
  join_request_prompt: null,
  join_message_required: false,
  needs_rules: false,
  rail_folder: null,
  stats_since: "2026-12-21T00:00:00Z",
  adult: false,
  adult_notice: false,
  accent: null,
  whiteboard: true,
  webhooks: true,
  id: "s1",
  name: "Abendrunde",
  owner_id: role === "owner" ? "me" : "owner",
  created_at: "2026-01-01T00:00:00Z",
  role,
  permissions: [],
  member_permissions: [],
  blocked: true,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  block,
});

const block = (overrides: Partial<Measure> = {}): Measure => ({
  reason: "Spam im Verzeichnis",
  until: "2027-01-31T23:00:00Z",
  contact: "mailto:abuse@example.org",
  ...overrides,
});

const REVIEW =
  "Um eine Überprüfung zu bitten, antworte auf die E-Mail, die du dazu bekommen hast.";

function render(listed: Server | undefined): string {
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <BlockedServerNotice serverId="s1" server={listed} />
    </QueryClientProvider>,
  );
}

describe("blocked server notice", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("says the operator blocked it, and lets a member leave", () => {
    const html = render(server("member"));
    expect(html).toContain("<h1>Abendrunde</h1>");
    expect(html).toContain(
      '<p class="auth-lead">Dieser Server wurde vom Betreiber gesperrt.</p>',
    );
    expect(html).toMatch(/<button[^>]*>Server verlassen<\/button>/);
    expect(html).not.toContain("Server löschen");
  });

  it("lets the owner delete it", () => {
    const html = render(server("owner"));
    expect(html).toMatch(/<button[^>]*>Server löschen<\/button>/);
    expect(html).not.toContain("Server verlassen");
  });

  it("offers nothing while it cannot tell owner from member", () => {
    const html = render(undefined);
    expect(html).toContain(
      "<h1>Dieser Server wurde vom Betreiber gesperrt.</h1>",
    );
    expect(html).not.toContain("<button");
  });

  it("says why, until when and whom the members can ask (GEL-176)", () => {
    const html = render(server("member", block()));
    const until = formatDate("2027-01-31T23:00:00Z", {
      dateStyle: "long",
      timeStyle: "short",
    });
    expect(html).toContain("<p>Grund: Spam im Verzeichnis</p>");
    expect(html).toContain(`<p>Bis ${until}</p>`);
    // The desktop's form: "31. Januar 2027 um 23:00".
    expect(html).toMatch(/<p>Bis \d{1,2}\. [A-Za-zä]+ 2027 um \d\d:\d\d<\/p>/);
    expect(html).toContain(
      '<p>Wende dich an den Betreiber: <a href="mailto:abuse@example.org">abuse@example.org</a></p>',
    );
    // Only the owner got the mail there is to answer.
    expect(html).not.toContain(REVIEW);
    expect(render(server("owner", block()))).toContain(REVIEW);
  });

  it("leaves out what the operator did not set", () => {
    const html = render(server("member", block({ reason: null, until: null })));
    expect(html).not.toContain("Grund:");
    expect(html).not.toContain("Bis ");
    expect(html).toContain("Wende dich an den Betreiber:");
  });

  it("links a web address as it is, in a new tab", () => {
    const html = render(
      server("member", block({ contact: "https://example.org/kontakt" })),
    );
    expect(html).toContain(
      'Wende dich an den Betreiber: <a href="https://example.org/kontakt" target="_blank" rel="noreferrer">https://example.org/kontakt</a>',
    );
  });

  it("points to the imprint without a contact, or with one it cannot follow", () => {
    for (const contact of [null, "javascript:alert(1)"]) {
      const html = render(server("member", block({ contact })));
      expect(html).toContain(
        'Wende dich an den Betreiber: <a href="/de/impressum" target="_blank" rel="noreferrer">Impressum</a>',
      );
      expect(html).not.toContain("javascript:");
    }
  });

  it("shows no details a cached list does not have", () => {
    const html = render(server("owner"));
    expect(html).not.toContain("Wende dich an den Betreiber");
    expect(html).not.toContain(REVIEW);
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    expect(render(server("member"))).toContain(
      "This server has been blocked by the operator.",
    );
    expect(render(server("member"))).toMatch(/>Leave server<\/button>/);
    expect(render(server("owner"))).toMatch(/>Delete server<\/button>/);
    const html = render(server("owner", block({ contact: null })));
    expect(html).toContain("Reason: Spam im Verzeichnis");
    expect(html).toContain("<p>Until ");
    expect(html).toContain(
      'Contact the operator: <a href="/en/imprint" target="_blank" rel="noreferrer">Imprint</a>',
    );
    expect(html).toContain(
      "To ask for a review, reply to the email you received about this.",
    );
  });
});
