import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";

const actions = vi.hoisted(() => ({
  voice: false,
  unread: false,
  live: false,
}));
vi.mock("./notificationActions.ts", async (original) => ({
  ...(await original<typeof import("./notificationActions.ts")>()),
  useNotificationActions: () => ({
    own: { level: null, muted: false, muted_until: null },
    muted: false,
    unread: actions.unread,
    serverMuted: false,
    inherited: "all",
    isLevel: (level: string | null) => level === "all",
    voice: actions.voice,
    setVoice: vi.fn(),
    live: actions.live,
    setLive: vi.fn(),
    mute: vi.fn(),
    unmute: vi.fn(),
    setLevel: vi.fn(),
    markRead: vi.fn(),
    openSettings: vi.fn(),
  }),
}));

import { NotificationSettingsForm } from "./NotificationSettingsDialog.tsx";
import type { NotificationTarget } from "./notificationTarget.ts";

function render(target: NotificationTarget) {
  return renderToStaticMarkup(
    <NotificationSettingsForm target={target} onDone={() => {}} />,
  );
}

afterEach(() => {
  actions.voice = false;
  actions.unread = false;
  actions.live = false;
  setLocale("de", { persist: false });
});

describe("the voice push in the notification dialog (#616)", () => {
  const server: NotificationTarget = {
    scope: "server",
    id: "s1",
    name: "Wohnzimmer",
  };

  it("is a switch of the server, off unless asked for", () => {
    const html = render(server);
    expect(html).toContain("Sprachkanäle");
    expect(html).toContain("Push, wenn ein Anruf beginnt");
    expect(html).toMatch(/<input[^>]*role="switch"/);
    expect(html).not.toMatch(/<input[^>]*role="switch"[^>]*checked=""/);

    actions.voice = true;
    expect(render(server)).toMatch(/<input[^>]*role="switch"[^>]*checked=""/);
  });

  it("is not offered for a channel or a direct message", () => {
    for (const target of [
      { scope: "channel", id: "c1", name: "#allgemein", serverId: "s1" },
      { scope: "channel", id: "d1", name: "Jonas", dm: true },
    ] satisfies NotificationTarget[]) {
      const html = render(target);
      expect(html).toContain("Stummschalten");
      expect(html).not.toContain('role="switch"');
    }
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    const html = render(server);
    expect(html).toContain("Voice channels");
    expect(html).toContain("Push when a call begins");
  });
});

// GEL-235: Live notices are a server's switch of their own, apart from the
// level, showing what holds.
describe("Live notices in the notification dialog", () => {
  const server: NotificationTarget = {
    scope: "server",
    id: "s1",
    name: "Wohnzimmer",
  };
  const live = (html: string) =>
    html.match(/<input[^>]*id="notify-live"[^>]*>/)?.[0];

  it("is a switch of the server that shows what holds", () => {
    const html = render(server);
    expect(html).toContain("Live-Hinweise");
    expect(html).toContain(
      "Wenn hier jemand live geht, unabhängig von der Benachrichtigungsstufe.",
    );
    expect(live(html)).toMatch(/role="switch"/);
    expect(live(html)).not.toContain('checked=""');
    actions.live = true;
    expect(live(render(server))).toContain('checked=""');
  });

  it("is not offered for a channel or a direct message", () => {
    for (const target of [
      { scope: "channel", id: "c1", name: "#allgemein", serverId: "s1" },
      { scope: "channel", id: "d1", name: "Jonas", dm: true },
    ] satisfies NotificationTarget[])
      expect(live(render(target))).toBeUndefined();
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    const html = render(server);
    expect(html).toContain("Live notices");
    expect(html).toContain(
      "When someone goes live here, whatever the message level.",
    );
  });
});

describe("mark as read in the notification dialog", () => {
  const channel: NotificationTarget = {
    scope: "channel",
    id: "c1",
    name: "#allgemein",
    serverId: "s1",
  };
  const button = (html: string) =>
    html.match(/<button[^>]*>Als gelesen markieren<\/button>/)?.[0];

  it("waits for something unread, like the row menu", () => {
    expect(button(render(channel))).toMatch(/disabled=""/);
    actions.unread = true;
    expect(button(render(channel))).toBeDefined();
    expect(button(render(channel))).not.toMatch(/disabled=""/);
  });
});

describe("the level choices in the notification dialog (GEL-203)", () => {
  it("open a server's with its default, a channel's with the server's level", () => {
    const server = render({ scope: "server", id: "s1", name: "Wohnzimmer" });
    expect(server).toContain("Server-Standard: Alle Nachrichten");
    expect(server).not.toContain("Wie der Server");

    const channel = render({
      scope: "channel",
      id: "c1",
      name: "#allgemein",
      serverId: "s1",
    });
    expect(channel).toContain("Wie der Server (Alle Nachrichten)");
    expect(channel).not.toContain("Server-Standard");

    setLocale("en", { persist: false });
    expect(render({ scope: "server", id: "s1", name: "Wohnzimmer" })).toContain(
      "Server default: All messages",
    );
  });
});
