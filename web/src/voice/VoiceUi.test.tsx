import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Conversation } from "../dms/types.ts";
import { formatUntil } from "../i18n/format.ts";
import { useLocale } from "../i18n/locale.ts";
import type { ServerDetail } from "../servers/types.ts";
import type { VoiceFlags } from "./roster.ts";
import type { VoiceState } from "./session.ts";

const fixture = vi.hoisted(() => ({
  voice: {} as VoiceState,
  server: undefined as ServerDetail | undefined,
  /** What a role preview of the server shows (GEL-110): `useServer` hands
   * it out, `useRawServer` the server as the API sent it. */
  previewed: undefined as ServerDetail | undefined,
  requestedServer: undefined as string | undefined,
  dms: [] as Conversation[],
  roster: {} as Record<string, Record<string, VoiceFlags>>,
  live: {} as Record<
    string,
    Record<string, Record<string, Partial<Record<"s" | "l", true>>>>
  >,
  /** The roster's watches: per server, per channel, per watcher, whose Lives. */
  watches: {} as Record<
    string,
    Record<string, Record<string, readonly string[]>>
  >,
  speaking: { call: null as string | null, users: {} as Record<string, true> },
  /** The window's width for `max-width` queries; null matches none. */
  width: null as number | null,
}));
vi.mock("./session.ts", () => ({
  useVoice: (select?: (state: VoiceState) => unknown) =>
    select ? select(fixture.voice) : fixture.voice,
  joinVoice: vi.fn(),
  retryPlayback: vi.fn(),
  leaveVoice: vi.fn(),
  toggleCamera: vi.fn(),
  toggleDeafen: vi.fn(),
  toggleMute: vi.fn(),
  toggleShare: vi.fn(),
  toggleSourceWatch: vi.fn(),
  retryMicrophone: vi.fn(),
  dismissLostCall: vi.fn(),
}));
// VoiceRoom reads the user through session.ts, useUserId through store.ts,
// so both hand out the same one.
const signedIn = vi.hoisted(() => ({
  useSession: (select: (state: unknown) => unknown) =>
    select({
      user: { id: "self", name: "Rafi", avatar_url: "/real-self.png" },
    }),
}));
vi.mock("../auth/session.ts", () => signedIn);
vi.mock("../auth/store.ts", () => signedIn);
vi.mock("../servers/queries.ts", () => ({
  useServer: (id: string | undefined) => {
    fixture.requestedServer = id;
    return { data: fixture.previewed ?? fixture.server };
  },
  useRawServer: (id: string | undefined) => {
    fixture.requestedServer = id;
    return { data: fixture.server };
  },
}));
vi.mock("../dms/queries.ts", () => ({
  useDms: () => ({ data: fixture.dms }),
  useDm: () => ({ data: undefined }),
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => (
    <a href={to}>{children}</a>
  ),
  // The ways to Settings → Audio (#570) navigate.
  useNavigate: () => () => Promise.resolve(),
}));
// The invite dialog as a mark: whether VoiceRoom keeps it mounted.
vi.mock("../components/InviteDialog.tsx", () => ({
  InviteDialog: ({ open }: { open: boolean }) => (
    <i data-invite-dialog={open ? "open" : "closed"} />
  ),
}));
vi.mock("../components/useMediaQuery.ts", () => ({
  useMediaQuery: (query: string) => {
    const max = /max-width: (\d+)px/.exec(query)?.[1];
    return fixture.width !== null && max !== undefined && fixture.width <= +max;
  },
}));
vi.mock("./roster.ts", () => ({
  EMPTY_OCCUPANCY: {},
  EMPTY_LIVE_PEOPLE: {},
  EMPTY_WATCHES: {},
  useVoiceRoster: (select: (state: unknown) => unknown) =>
    select({
      byServer: fixture.roster,
      live: fixture.live,
      watches: fixture.watches,
      calls: {},
    }),
}));
vi.mock("./speaking.ts", () => ({
  useSpeakingUsers: (serverId: string, channelId: string) =>
    fixture.speaking.call === `${serverId}/${channelId}`
      ? fixture.speaking.users
      : {},
}));
vi.mock("./VoiceTile.tsx", () => ({
  VoiceTile: ({
    stream,
    label,
    own,
    speaking,
    liveCaption,
  }: {
    stream: MediaStream | null;
    label: string;
    own?: boolean;
    speaking?: boolean;
    liveCaption?: { name: string; watchers: ReactNode };
  }) => (
    <span
      data-source={stream?.id ?? "none"}
      data-speaking={speaking}
      data-own={own || undefined}
    >
      {label}
      {liveCaption ? (
        <i data-caption={liveCaption.name}>{liveCaption.watchers}</i>
      ) : null}
    </span>
  ),
}));

// A static render shows a store's initial state; push-to-talk is read as it
// is set here.
vi.mock("./pushToTalk.ts", async (original) => {
  const actual = await original<typeof import("./pushToTalk.ts")>();
  const current = (select: (state: unknown) => unknown) =>
    select(actual.usePushToTalk.getState());
  return {
    ...actual,
    usePushToTalk: Object.assign(current, actual.usePushToTalk),
  };
});

vi.mock("./settings.ts", async (original) => {
  const actual = await original<typeof import("./settings.ts")>();
  const current = (select?: (state: unknown) => unknown) =>
    select
      ? select(actual.useMediaSettings.getState())
      : actual.useMediaSettings.getState();
  return {
    ...actual,
    useMediaSettings: Object.assign(current, actual.useMediaSettings),
  };
});

vi.mock("./userVolume.ts", async (original) => {
  const actual = await original<typeof import("./userVolume.ts")>();
  const current = (select: (state: unknown) => unknown) =>
    select(actual.useUserVolumes.getState());
  return {
    ...actual,
    useUserVolumes: Object.assign(current, actual.useUserVolumes),
  };
});

import { VoiceRoom } from "./VoiceRoom.tsx";
import {
  LiveMenuItems,
  VoiceAudioToggles,
  VoiceControls,
} from "../components/VoiceControls.tsx";
import {
  ConnectionDetails,
  VoiceSessionControls,
} from "../components/VoiceSessionControls.tsx";
import { callAnnouncement } from "./callBar.ts";
import { CallSound } from "./QuickCallSettings.tsx";
import { resetPushToTalkForTests, usePushToTalk } from "./pushToTalk.ts";
import { resetUserVolumesForTests, useUserVolumes } from "./userVolume.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";

const stream = { id: "source-from-a" } as MediaStream;
const server = {
  id: "a",
  role: "member",
  // A member's voice flags as migration 0060 left them (GEL-84).
  permissions: [
    "join_voice",
    "speak",
    "camera",
    "voice_activity",
    "create_invites",
  ],
  members: [],
  roles: [],
  channels: [],
} as unknown as ServerDetail;
/** The opening tag of the control with this name, or null. */
function control(html: string, label: string): string | null {
  return (
    html.match(new RegExp(`<button[^>]*aria-label="${label}"[^>]*>`))?.[0] ??
    null
  );
}
/** The Live menu's entry with this label, through its hint, or null. */
function entry(html: string, label: string): string | null {
  return (
    html.match(
      new RegExp(
        `<button[^>]*role="menuitem"[^>]*>(?:(?!</button>).)*?<strong>${label}</strong>(?:(?!</button>).)*</button>`,
      ),
    )?.[0] ?? null
  );
}

beforeEach(() => {
  fixture.voice = {
    status: "idle",
    connection: "idle",
    mic: "live",
    lostCall: null,
    serverId: null,
    channelId: null,
    channelName: null,
    muted: false,
    deafened: false,
    modMuted: false,
    modDeafened: false,
    testMuted: false,
    cameraPreview: false,
    camera: false,
    sharing: false,
    liveSeat: "ready",
    sourceWatchSupported: true,
    sourceAudio: { s: "off" },
    sourceSubscriptions: {},
    liveViewModes: {},
    liveLimits: {},
    localCamera: null,
    localScreen: null,
    remote: {},
    participants: {},
    playbackBlocked: false,
  };
  fixture.roster = {};
  fixture.watches = {};
  fixture.live = {
    a: { stage: { alice: { s: true } } },
    b: { stage: { bob: { s: true } } },
  };
  fixture.server = undefined;
  fixture.previewed = undefined;
  fixture.requestedServer = undefined;
  fixture.dms = [];
  fixture.width = null;
  // A desktop browser: the capture controls depend on what the client can do.
  vi.stubGlobal("navigator", {
    mediaDevices: { getDisplayMedia() {}, getUserMedia() {} },
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
  fixture.speaking = { call: null, users: {} };
  resetMediaSettingsForTests();
});

describe("active media UI", () => {
  it("says who is live outside the room, with no pictures and no watching from outside", () => {
    fixture.roster = {
      a: { alice: { channelId: "stage", muted: false, deafened: false } },
    };
    const html = renderToStaticMarkup(
      <VoiceRoom
        server={{
          ...server,
          members: [
            {
              user_id: "alice",
              name: "Alice",
              username: "alice",
              avatar_url: null,
              nickname: null,
              server_avatar_url: null,
              joined_at: "",
              deactivated: false,
              bot: false,
              role: "member",
              role_ids: [],
            },
          ],
        }}
        channelId="stage"
        channelName="Stage"
      />,
    );
    expect(html).toContain("Alice ist da. Alice ist live.");
    expect(html).toContain("Im Raum · Live");
    // Watching takes coming along: the way in is the only action.
    expect(html).toContain("Beitreten</button>");
    expect(html).not.toContain("Zuschauen");
    expect(html).not.toContain("data-source=");
  });
  it("does not render Voice remote media outside its active room", () => {
    // Bob is live in the other server's room too; the call's stream of him
    // belongs to the room it came from.
    fixture.roster = {
      b: { bob: { channelId: "stage", muted: false, deafened: false } },
    };
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      participants: { bob: { pubs: ["s"] } },
      remote: { bob: { s: stream } },
    });
    const html = renderToStaticMarkup(
      <VoiceRoom
        server={{ ...server, id: "b" }}
        channelId="stage"
        channelName="Stage B"
      />,
    );
    expect(html).not.toContain('data-source="source-from-a"');
    // Joined elsewhere, the way in says what it does, and is its own name.
    expect(html).toContain("Hierher wechseln</button>");
    expect(html).not.toContain('aria-label="Beitreten"');
  });
  it("puts every Live in the room on the stage", () => {
    fixture.live = { a: { stage: { bob: { s: true }, alice: { s: true } } } };
    fixture.roster = {
      a: {
        alice: { channelId: "stage", muted: false, deafened: false },
        bob: { channelId: "stage", muted: false, deafened: false },
      },
    };
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      participants: { alice: { pubs: ["s"] }, bob: { pubs: ["s"] } },
      remote: { alice: { s: stream }, bob: { s: { id: "bob-screen" } } },
    });
    const html = renderToStaticMarkup(
      <VoiceRoom server={server} channelId="stage" channelName="Stage" />,
    );
    expect(html).toContain('data-source="source-from-a"');
    expect(html).toContain('data-source="bob-screen"');
    expect(html.match(/— Live</g)).toHaveLength(2);
    // Someone is live: Fokus, whoever went live first in front, the other
    // Live and the people in the row under it.
    expect(html).toContain('data-view="fokus"');
    expect(html).toMatch(
      /<li class="voice-stage-item is-focus">(?:(?!<\/li>).)*data-source="bob-screen"/,
    );
    expect(html).toMatch(
      /<li class="voice-stage-item is-strip">(?:(?!<\/li>).)*data-source="source-from-a"/,
    );
    expect(
      html.match(
        /<li class="voice-room-participant voice-stage-item is-strip"/g,
      ),
    ).toHaveLength(3);
    expect(html).not.toContain('aria-label="Ohne Kamera"');
    expect(html).toContain(
      '<p class="voice-header-facts">3 im Kanal · 2 Live</p>',
    );
    // The row says who is live, in a line of its own (#521).
    expect(html.match(/>Ist live<\/span>/g)).toHaveLength(2);
  });

  it("shows real avatars and disconnected self, without fictional activity or capture", () => {
    fixture.live = {};
    fixture.roster = {
      a: {
        alice: { channelId: "stage", muted: true, deafened: false },
        bob: { channelId: "other", muted: false, deafened: false },
      },
    };
    const html = renderToStaticMarkup(
      <VoiceRoom
        server={{
          ...server,
          members: [
            {
              user_id: "alice",
              name: "Alice",
              username: "alice",
              avatar_url:
                "/api/avatars/0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60/7c9e6679-7425-40de-944b-e07fc1f90ae7",
              nickname: null,
              server_avatar_url: null,
              joined_at: "",
              deactivated: false,
              bot: false,
              role: "member",
              role_ids: [],
            },
            {
              user_id: "bob",
              name: "Bob",
              username: "bob",
              avatar_url: null,
              nickname: null,
              server_avatar_url: null,
              joined_at: "",
              deactivated: false,
              bot: false,
              role: "member",
              role_ids: [],
            },
          ],
        }}
        channelId="stage"
        channelName="Wohnzimmer"
      />,
    );
    expect(html).toContain('class="voice-room"');
    expect(html).toContain("Alice");
    expect(html).toContain(
      "/api/avatars/0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60/7c9e6679-7425-40de-944b-e07fc1f90ae7",
    );
    expect(html).toContain("Stumm");
    // One line on who is there, and a free seat instead of a card for self.
    expect(html).toContain("Alice ist da.");
    expect(html).not.toContain("(du)");
    expect(html).not.toContain("noch nicht verbunden");
    // The seat says "Beitreten" too (GEL-167; VoiceRoom.browser.test.tsx
    // clicks it).
    expect(html.match(/<li class="voice-room-seat"/g)).toHaveLength(1);
    expect(html.match(/>Beitreten<\/button>/g)).toHaveLength(2);
    expect(html).not.toContain("Platz frei");
    // The visible text is the button's name.
    expect(html).toMatch(/<button[^>]*>(?:<svg.*?<\/svg>)?Beitreten<\/button>/);
    expect(html).not.toContain('aria-label="Beitreten"');
    expect(html).toContain('aria-label="Mikrofon testen"');
    expect(html).toContain('aria-label="Anrufeinstellungen"');
    expect(html).not.toContain("Bob");
    expect(html).not.toContain("Spricht gerade");
    expect(html).not.toContain("Zuschauen");
    expect(html).not.toContain("Mikrofonpegel");
  });

  it("offers the microphone and headset to join with beside Beitreten", () => {
    const room = () =>
      renderToStaticMarkup(
        <VoiceRoom server={server} channelId="stage" channelName="Lounge" />,
      );
    let html = room();
    const join = html.indexOf("Beitreten</button>");
    expect(join).toBeGreaterThan(-1);
    expect(html.indexOf('aria-label="Stummschalten"')).toBeGreaterThan(join);
    expect(control(html, "Stummschalten")).toContain('aria-pressed="false"');
    expect(control(html, "Taubschalten")).toContain('aria-pressed="false"');
    // As this device keeps them; deafened closes the microphone too.
    useMediaSettings.getState().patch({ joinDeafened: true });
    html = room();
    expect(control(html, "Stummschalten")).toContain('aria-pressed="true"');
    expect(control(html, "Taubschalten")).toContain('aria-pressed="true"');
    // In a call elsewhere they are that call's, which a switch keeps.
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "b",
      channelId: "stage",
      muted: true,
      deafened: false,
    });
    html = room();
    expect(html).toContain("Hierher wechseln</button>");
    expect(control(html, "Stummschalten")).toContain('aria-pressed="true"');
    expect(control(html, "Taubschalten")).toContain('aria-pressed="false"');
    // Without the permission to join there is nothing to choose.
    html = renderToStaticMarkup(
      <VoiceRoom
        server={{ ...server, permissions: [] }}
        channelId="stage"
        channelName="Lounge"
      />,
    );
    expect(control(html, "Stummschalten")).toBeNull();
  });

  it("shows the immediately joined self once, before the roster echo", () => {
    fixture.live = {};
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      muted: true,
      deafened: true,
    });
    const html = renderToStaticMarkup(
      <VoiceRoom server={server} channelId="stage" channelName="Wohnzimmer" />,
    );
    expect(
      html.match(
        /Rafi<\/span><\/span><span class="voice-room-self"> \(du\)<\/span>/g,
      ),
    ).toHaveLength(1);
    expect(html).toContain("Taub");
    expect(html).not.toContain("Du bist noch nicht verbunden");
    expect(html).not.toContain("Beitreten");
    expect(html).not.toContain('aria-label="Stummschalten"');
    expect(html).not.toContain("Verlassen");
    const controls = renderToStaticMarkup(<VoiceSessionControls />);
    expect(control(controls, "Stummschalten")).toContain('aria-pressed="true"');
    expect(controls).toContain("Verlassen");
  });

  it("names the stage views Grid, Focus and Cinema in English", () => {
    fixture.live = {};
    fixture.roster = {
      a: { alice: { channelId: "stage", muted: false, deafened: false } },
    };
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      participants: { alice: { pubs: ["v", "s"] } },
      remote: { alice: { v: stream, s: stream } },
    });
    useLocale.setState({ locale: "en" });
    try {
      const html = renderToStaticMarkup(
        <VoiceRoom
          server={{ ...server, id: "a" }}
          channelId="stage"
          channelName="Room"
        />,
      );
      expect(html).toMatch(
        /<button type="button" class="voice-stage-kino" aria-keyshortcuts="K" title="Cinema \(K\)"[^>]*>(?:<svg.*?<\/svg>)?<span class="voice-stage-label">Cinema<\/span><\/button>/,
      );
      expect(html).toMatch(
        /role="radiogroup" aria-label="View"(?:(?!<\/div>).)*>(?:<svg.*?<\/svg>)?<span class="voice-stage-label">Grid(?:(?!<\/div>).)*>(?:<svg.*?<\/svg>)?<span class="voice-stage-label">Focus/,
      );
      expect(html).toContain("2 in the channel · 1 live");
    } finally {
      useLocale.setState({ locale: "de" });
    }
  });

  it("draws the channel header with the facts, the view and Kino in the call", () => {
    fixture.live = { a: { stage: { alice: { s: true } } } };
    fixture.roster = {
      a: { alice: { channelId: "stage", muted: false, deafened: false } },
    };
    const page = () =>
      renderToStaticMarkup(
        <VoiceRoom
          server={server}
          channelId="stage"
          channelName="Stage"
          title={<h1>Stage</h1>}
          hint={<i data-live-pill="" />}
          actions={<i data-members-toggle="" />}
        />,
      );
    const header = (html: string) =>
      /<header class="lr-channel-header">(.*?)<\/header>/.exec(html)?.[1] ?? "";

    // Outside the call: the name, the Live pill and the members, as shipped;
    // the room's line stays in the room.
    const outside = page();
    expect(header(outside)).toBe(
      '<h1>Stage</h1><i data-live-pill=""></i><span class="lr-channel-header-spacer"></span><i data-members-toggle=""></i>',
    );
    expect(outside).toContain(
      '<p class="voice-room-summary">Jemand ist da. Jemand ist live.</p>',
    );

    // In the call with a Live: facts after the name, then "Leute holen", the
    // view, Kino and the stage's options before the members; no pill and no
    // bar over the stage.
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      participants: { alice: { pubs: ["s"] } },
      remote: { alice: { s: stream } },
    });
    const staged = page();
    expect(header(staged)).toMatch(
      /^<h1>Stage<\/h1><p class="voice-header-facts">2 im Kanal · 1 Live<\/p><span class="lr-channel-header-spacer"><\/span><button type="button" class="voice-stage-kino"[^>]*>.*Leute holen<\/span><\/button><div role="radiogroup" aria-label="Ansicht" class="ui-chip-group voice-stage-views">.*<button type="button" class="voice-stage-kino"[^>]*>.*Kino<\/span><\/button><button type="button" class="voice-stage-kino voice-stage-options"[^>]* aria-label="Bühne anpassen"[^>]*>.*<\/button><i data-members-toggle=""><\/i>$/,
    );
    expect(staged).not.toContain("data-live-pill");
    expect(staged).not.toContain("voice-stage-bar");
    expect(staged).not.toContain("voice-room-summary");
    // The header sits over the room, outside its scrolling body.
    expect(staged).toMatch(
      /<\/header><div class="min-h-0 flex-1 overflow-y-auto"><section class="voice-room"/,
    );

    // In the call without pictures: who is there, and nothing to switch.
    fixture.voice.participants = {};
    fixture.voice.remote = {};
    fixture.live = {};
    const people = page();
    expect(header(people)).toMatch(
      /^<h1>Stage<\/h1><p class="voice-header-facts">Du bist hier mit Jemand\.<\/p><span class="lr-channel-header-spacer"><\/span><button type="button" class="voice-stage-kino"[^>]*>.*Leute holen<\/span><\/button><i data-members-toggle=""><\/i>$/,
    );
    expect(people).not.toContain("voice-room-summary");
  });

  it("keeps only the name, who to ring, the stage's options and the members in a phone's header", () => {
    fixture.width = 390;
    fixture.live = { a: { stage: { alice: { s: true } } } };
    fixture.roster = {
      a: { alice: { channelId: "stage", muted: false, deafened: false } },
    };
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      participants: { alice: { pubs: ["s"] } },
      remote: { alice: { s: stream } },
    });
    const page = () =>
      renderToStaticMarkup(
        <VoiceRoom
          server={server}
          channelId="stage"
          channelName="Stage"
          title={<h1>Stage</h1>}
          hint={<i data-live-pill="" />}
          actions={<i data-members-toggle="" />}
        />,
      );
    const staged = page();
    expect(staged).toMatch(
      /<header class="lr-channel-header"><h1>Stage<\/h1><span class="lr-channel-header-spacer"><\/span><button type="button" aria-label="Leute holen"[^>]*><svg.*?<\/svg><\/button><button type="button" class="voice-stage-kino voice-stage-options"[^>]*><svg.*?<\/svg><\/button><i data-members-toggle=""><\/i><\/header>/,
    );
    // The facts open the room's body instead.
    expect(staged).toMatch(
      /<section class="voice-room"[^>]*><p class="voice-room-summary">2 im Kanal · 1 Live<\/p>/,
    );

    fixture.voice.participants = {};
    fixture.voice.remote = {};
    fixture.live = {};
    expect(page()).toMatch(
      /<section class="voice-room"[^>]*><p class="voice-room-summary">Du bist hier mit Jemand\.<\/p>/,
    );
  });

  it("keeps camera and screen media scoped to the exact active server and channel", () => {
    fixture.live = {};
    fixture.roster = {
      a: { alice: { channelId: "stage", muted: false, deafened: false } },
      b: { alice: { channelId: "stage", muted: false, deafened: false } },
    };
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      participants: { alice: { pubs: ["v", "s"] } },
      remote: { alice: { v: stream, s: stream } },
    });
    const render = (id: string, channelId = "stage") =>
      renderToStaticMarkup(
        <VoiceRoom
          server={{ ...server, id }}
          channelId={channelId}
          channelName="Room"
        />,
      );
    const html = render("a");
    expect(html.match(/data-source="source-from-a"/g)).toHaveLength(2);
    // Live and camera are tiles of the stage: Alice is live, so her Live
    // is in front and her camera, her entry, in the row with the own seat.
    expect(html.match(/<li class="voice-room-participant/g)).toHaveLength(2);
    expect(html).toMatch(
      /<li class="voice-room-participant has-video voice-stage-item is-strip"(?:(?!<\/li>).)*data-source="source-from-a"/,
    );
    expect(html).toContain("Im Raum · Live");
    expect(html).not.toContain("Bildschirm");
    // Kino, by its button or K.
    expect(html).toMatch(
      /<button type="button" class="voice-stage-kino" aria-keyshortcuts="K"[^>]*>(?:<svg.*?<\/svg>)?<span class="voice-stage-label">Kino<\/span><\/button>/,
    );
    // The views to switch between, Fokus picked by the Live.
    expect(html).toMatch(
      /role="radiogroup" aria-label="Ansicht"(?:(?!<\/div>).)*aria-checked="false"[^>]*>(?:<svg.*?<\/svg>)?<span class="voice-stage-label">Raster(?:(?!<\/div>).)*aria-checked="true"[^>]*>(?:<svg.*?<\/svg>)?<span class="voice-stage-label">Fokus/,
    );
    expect(render("b")).not.toContain('data-source="source-from-a"');
    expect(render("a", "other")).not.toContain('data-source="source-from-a"');
  });

  // GEL-152: a picture received from someone keeps the screen on; the own
  // camera and the own Live are previews and do not.
  it("tells the own camera and Live from other people's", () => {
    fixture.live = {};
    fixture.roster = {
      a: {
        self: { channelId: "stage", muted: false, deafened: false },
        alice: { channelId: "stage", muted: false, deafened: false },
      },
    };
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      camera: true,
      sharing: true,
      localCamera: { id: "own-camera" },
      localScreen: { id: "own-screen" },
      participants: { alice: { pubs: ["v", "s"] } },
      remote: {
        alice: { v: { id: "alice-camera" }, s: { id: "alice-screen" } },
      },
    });
    const html = renderToStaticMarkup(
      <VoiceRoom server={server} channelId="stage" channelName="Room" />,
    );
    const tiles = [...html.matchAll(/<span data-source="([^"]*)"([^>]*)>/g)]
      .map(([, source, rest]) => [source, rest.includes('data-own="true"')])
      .sort();
    expect(tiles).toEqual([
      ["alice-camera", false],
      ["alice-screen", false],
      ["own-camera", true],
      ["own-screen", true],
    ]);
  });

  it("respects join rights, and offers no watching from outside", () => {
    const html = renderToStaticMarkup(
      <VoiceRoom
        server={{ ...server, permissions: [] }}
        channelId="stage"
        channelName="Stage"
      />,
    );
    expect(html).not.toContain('aria-label="Beitreten"');
    expect(html).toContain("Keine Berechtigung für Sprachkanäle.");
    expect(html).not.toMatch(/zuschauen|Zuschauen/);
    expect(html).toContain("Mikrofon testen");
  });

  // GEL-113: a timeout says until when in place of "Beitreten".
  it("says until when a timeout keeps the user out", () => {
    const until = new Date(Date.now() + 60 * 60_000).toISOString();
    const html = renderToStaticMarkup(
      <VoiceRoom
        server={{ ...server, timeout_until: until }}
        channelId="stage"
        channelName="Stage"
      />,
    );
    expect(html).not.toMatch(/>Beitreten<\/button>/);
    expect(html).toContain(`Du hast eine Auszeit bis ${formatUntil(until)}.`);
    expect(html).not.toContain("Keine Berechtigung für Sprachkanäle.");
  });

  // GEL-157: and a new member's waiting period how long it still runs.
  it("says how long a new member still waits in place of Beitreten", () => {
    const until = new Date(Date.now() + 3 * 60_000 - 1_000).toISOString();
    const html = renderToStaticMarkup(
      <VoiceRoom
        server={{ ...server, waiting_until: until }}
        channelId="stage"
        channelName="Stage"
      />,
    );
    expect(html).not.toMatch(/>Beitreten<\/button>/);
    expect(html).toContain("Du kannst in 3 Minuten schreiben.");
  });

  it("shows no bar outside a call", () => {
    const html = renderToStaticMarkup(<VoiceSessionControls />);
    expect(html).toContain('role="status" class="sr-only"');
    expect(html).not.toContain('aria-label="Aktive Medien"');
    expect(html).not.toMatch(/zuschauen|Zuschauen/);
  });
  it("names a conversation's call once and leads to the conversation (GEL-322)", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "d1",
      channelId: "d1",
      channelName: "Ada",
      connection: "connected",
    });
    fixture.dms = [
      {
        id: "d1",
        kind: "dm",
        callable: true,
        created_at: "2026-12-01T00:00:00Z",
        peer: { id: "ada", name: "Ada", avatar_url: null },
      },
    ];
    const html = renderToStaticMarkup(<VoiceSessionControls />);
    expect(html).toContain('<a href="/d/$channelId"><span>Ada</span></a>');
    // Everyone in it may speak, show their camera and go live.
    expect(html).toContain('aria-label="Kamera');
    expect(fixture.requestedServer).toBeUndefined();
  });
  it("uses active Voice server rights and always exposes Live stop and Leave", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      channelName: "Voice A",
      sharing: true,
    });
    fixture.server = { ...server, permissions: [] };
    const html = renderToStaticMarkup(<VoiceSessionControls />);
    expect(fixture.requestedServer).toBe("a");
    expect(html).toContain("Voice A");
    expect(control(html, "Live gehen")).toContain('aria-pressed="true"');
    expect(control(html, "Live gehen")).toContain("voice-control-live");
    expect(control(html, "Live gehen")).not.toContain("opacity-50");
    expect(html).toContain("Verlassen");
    const menu = () =>
      renderToStaticMarkup(
        <LiveMenuItems
          canLive={fixture.server!.permissions.includes("go_live")}
        />,
      );
    expect(entry(menu(), "Live beenden")).not.toContain("aria-disabled");
    expect(entry(menu(), "Live gehen")).toBeNull();
    fixture.voice.sharing = false;
    // Without go_live the way in stays in sight and says why it is shut.
    const denied = entry(menu(), "Live gehen");
    expect(denied).toContain('aria-disabled="true"');
    expect(denied).toContain("In diesem Server darfst du nicht live gehen.");
    expect(
      control(renderToStaticMarkup(<VoiceSessionControls />), "Live gehen"),
    ).toContain("opacity-50");
    fixture.server.permissions = ["go_live"];
    expect(entry(menu(), "Live gehen")).not.toContain("aria-disabled");
    expect(entry(menu(), "Live gehen")).toContain("Sehen alle im Sprachkanal");
  });
  it("ends the own Live with one click beside its list of watchers (GEL-234)", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      channelName: "Voice A",
    });
    const bar = () => renderToStaticMarkup(<VoiceControls canLive />);
    expect(control(bar(), "Live beenden")).toBeNull();
    expect(control(bar(), "Live gehen")).toContain(
      'aria-keyshortcuts="Control+Shift+L"',
    );
    fixture.voice.sharing = true;
    expect(control(bar(), "Live gehen")).toContain('aria-haspopup="dialog"');
    expect(control(bar(), "Live beenden")).toContain(
      'aria-keyshortcuts="Control+Shift+L"',
    );
  });
  it("offers Neu beitreten in the Live menu where the right came after the seat (GEL-234)", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      liveSeat: "outdated",
    });
    const menu = (canLive = true) =>
      renderToStaticMarkup(<LiveMenuItems canLive={canLive} />);
    expect(entry(menu(), "Live gehen")).toContain('aria-disabled="true"');
    expect(entry(menu(), "Live gehen")).toContain(
      "Dein Recht, live zu gehen, gilt erst nach einem neuen Beitritt.",
    );
    expect(entry(menu(), "Neu beitreten")).toContain(
      "Der Ton setzt dabei kurz aus.",
    );
    expect(entry(menu(false), "Neu beitreten")).toBeNull();
    expect(entry(menu(false), "Live gehen")).toContain(
      "In diesem Server darfst du nicht live gehen.",
    );
    fixture.voice.liveSeat = "renewing";
    expect(entry(menu(), "Neu beitreten")).toBeNull();
    expect(entry(menu(), "Live gehen")).toContain('aria-disabled="true"');
    expect(entry(menu(), "Live gehen")).toContain(
      "Du trittst gerade neu bei …",
    );
  });
  it("keeps the running call's own rights during a role preview (GEL-110)", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      channelName: "Voice A",
    });
    fixture.server = { ...server, permissions: ["go_live"] };
    fixture.previewed = { ...server, permissions: [] };
    const html = renderToStaticMarkup(<VoiceSessionControls />);
    expect(control(html, "Live gehen")).not.toContain("opacity-50");
  });
  it("adds one speaker for the Live's sound while a Live plays", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "b",
      channelId: "stage",
      channelName: "Voice B",
    });
    fixture.server = server;
    const quiet = renderToStaticMarkup(<VoiceSessionControls />);
    expect(control(quiet, "Live-Ton")).toBeNull();
    fixture.voice.sourceSubscriptions = { bob: { s: true } };
    const html = renderToStaticMarkup(<VoiceSessionControls />);
    expect(control(html, "Live-Ton")).toContain('aria-haspopup="dialog"');
    // No slider across the bar: the volumes open from the speaker.
    expect(html).not.toContain('type="range"');
    expect(html).not.toContain("voice-session-mix");
  });
  it("rests both volumes while deafened and says why", () => {
    fixture.voice.deafened = true;
    const html = renderToStaticMarkup(<CallSound />);
    expect(html.match(/<input[^>]*disabled=""/g)).toHaveLength(2);
    expect(html).toContain("Taubgeschaltet.");
    // The stream's mute stays in reach for after.
    expect(control(html, "Live-Ton stummschalten")).not.toContain("disabled");
  });
  it("keeps one name per toggle and says its state with aria-pressed", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
    });
    const tags = () => {
      const html = renderToStaticMarkup(<VoiceControls canLive />);
      return ["Stummschalten", "Taubschalten", "Kamera", "Live gehen"].map(
        (label) => control(html, label),
      );
    };
    for (const tag of tags()) expect(tag).toContain('aria-pressed="false"');
    Object.assign(fixture.voice, {
      muted: true,
      deafened: true,
      camera: true,
      sharing: true,
    });
    for (const tag of tags()) expect(tag).toContain('aria-pressed="true"');
    const [mic, deafen, camera, live] = tags();
    // The shortcut is the control's; what a press does is in its styled
    // tooltip (callTip), not in a browser `title`.
    expect(mic).toContain('aria-keyshortcuts="Control+Shift+M"');
    expect(deafen).toContain('aria-keyshortcuts="Control+Shift+D"');
    for (const tag of tags()) expect(tag).not.toContain("title=");
    // A camera that is on wears the accent pill, a Live the red one.
    expect(camera).toContain("is-on");
    expect(live).toContain("voice-control-live");
    // While live a press lists the watchers, with "Live beenden" (#521).
    expect(live).toContain('aria-haspopup="dialog"');
  });
  it("says Stumm or Taub beside a closed microphone or headset", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
    });
    const words = (html = renderToStaticMarkup(<VoiceControls />)) => {
      return ["Stummschalten", "Taubschalten"].map(
        (label) =>
          html
            .match(
              new RegExp(
                `<button[^>]*aria-label="${label}"[^>]*>([\\s\\S]*?)</button>`,
              ),
            )?.[1]
            .match(/class="voice-control-text"[^>]*>([^<]*)</)?.[1] ?? null,
      );
    };
    expect(words()).toEqual([null, null]);
    fixture.voice.muted = true;
    expect(words()).toEqual(["Stumm", null]);
    // Deafened, the headset says it for both, as a participant's state does.
    fixture.voice.deafened = true;
    expect(words()).toEqual([null, "Taub"]);
    // The fullscreen strip keeps to its icons, as the desktop app's does.
    expect(words(renderToStaticMarkup(<VoiceAudioToggles />))).toEqual([
      null,
      null,
    ]);
  });
  it("locks the microphone and the headset a moderator closed, and says so (GEL-145)", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      modMuted: true,
      modDeafened: true,
    });
    const html = renderToStaticMarkup(<VoiceControls />);
    const mic = control(html, "Stummschalten");
    const headset = control(html, "Taubschalten");
    for (const tag of [mic, headset]) {
      expect(tag).toContain('aria-pressed="true"');
      expect(tag).toContain('aria-disabled="true"');
    }
    expect(mic).toContain(
      'aria-description="Von einem Moderator stummgeschaltet"',
    );
    expect(headset).toContain(
      'aria-description="Von einem Moderator taub geschaltet"',
    );
    expect(headset).not.toContain("aria-keyshortcuts");
  });
  it("locks the microphone while its test runs, and says so; a moderator's mute is the stronger reason (GEL-170)", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      testMuted: true,
    });
    const bar = () => renderToStaticMarkup(<VoiceControls />);
    const mic = () => control(bar(), "Stummschalten");
    expect(mic()).toContain('aria-pressed="true"');
    expect(mic()).toContain('aria-disabled="true"');
    expect(mic()).toContain(
      'aria-description="Stumm, solange der Mikrofontest läuft"',
    );
    expect(bar()).toContain(">Stumm</span>");
    fixture.voice.modMuted = true;
    expect(mic()).toContain(
      'aria-description="Von einem Moderator stummgeschaltet"',
    );
  });
  // GEL-169: the call settings without leaving the stage.
  it("puts an arrow to the call settings beside the microphone and the headset", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
    });
    const names = (html: string) =>
      [...html.matchAll(/<button[^>]*aria-label="([^"]*)"/g)].map(
        (match) => match[1],
      );
    const bar = renderToStaticMarkup(<VoiceControls />);
    expect(names(bar).slice(0, 4)).toEqual([
      "Stummschalten",
      "Eingabeeinstellungen",
      "Taubschalten",
      "Ausgabeeinstellungen",
    ]);
    for (const label of ["Eingabeeinstellungen", "Ausgabeeinstellungen"])
      expect(control(bar, label)).toContain(
        'aria-haspopup="dialog" aria-expanded="false"',
      );
    // Without a microphone the way to another one stays.
    fixture.voice.mic = "unavailable";
    expect(names(renderToStaticMarkup(<VoiceControls />)).slice(0, 2)).toEqual([
      "Kein Mikrofon",
      "Eingabeeinstellungen",
    ]);
    // The fullscreen strip keeps to mute and deafen.
    expect(names(renderToStaticMarkup(<VoiceAudioToggles />))).toEqual([
      "Kein Mikrofon",
      "Taubschalten",
    ]);
  });
  it("offers going live and its sound in the Live menu", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
    });
    const html = renderToStaticMarkup(<LiveMenuItems canLive />);
    expect(html.match(/role="menuitem"/g)).toHaveLength(1);
    expect(entry(html, "Live gehen")).toContain("Sehen alle im Sprachkanal");
    expect(html).toMatch(
      /role="menuitemcheckbox" aria-label="Ton mitsenden" aria-checked="false"/,
    );
    expect(html).not.toMatch(/Go Live|Bildschirm teilen|Teilen/);
    // While live, ending it takes the first place.
    fixture.voice.sharing = true;
    const live = renderToStaticMarkup(<LiveMenuItems canLive />);
    expect(live.indexOf("<strong>Live beenden</strong>")).toBe(
      live.indexOf("<strong>"),
    );
    expect(entry(live, "Live gehen")).toBeNull();
  });
  it("tells a missing or held-back microphone from a working one", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      mic: "denied",
    });
    const render = () => renderToStaticMarkup(<VoiceControls />);
    expect(control(render(), "Stummschalten")).toBeNull();
    expect(control(render(), "Kein Mikrofon")).toContain(
      'aria-haspopup="dialog"',
    );
    expect(render()).toContain("voice-control-dot");
    fixture.voice.mic = "unavailable";
    expect(control(render(), "Kein Mikrofon")).not.toBeNull();
    try {
      usePushToTalk.setState({ active: true, open: false });
      fixture.voice.mic = "ptt-idle";
      const idle = render();
      expect(control(idle, "Stummschalten")).toContain("is-ptt-idle");
      expect(idle).toContain(">PTT</span>");
      usePushToTalk.setState({ open: true });
      fixture.voice.mic = "live";
      expect(control(render(), "Stummschalten")).toContain("is-talking");
    } finally {
      resetPushToTalkForTests();
    }
  });
  it("says how the connection is doing", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      channelName: "Zocken",
      connection: "connecting",
    });
    fixture.server = { ...server, name: "Spieleabend" } as ServerDetail;
    const render = () => renderToStaticMarkup(<VoiceSessionControls />);
    expect(render()).toContain("Verbinde …");
    expect(render()).toContain("Zocken · Spieleabend");
    expect(render()).not.toContain("voice-quality-bars");
    fixture.voice.connection = "reconnecting";
    expect(render()).toContain("Verbindung wird wiederhergestellt …");
    // Away from a live connection the button names the state it shows,
    // not the last measurement.
    expect(render()).toContain(
      'aria-label="Verbindung wird wiederhergestellt … – Details anzeigen"',
    );
    fixture.voice.connection = "connected";
    expect(render()).toContain(">Verbunden<");
    expect(render()).toContain(
      'aria-label="Verbindung: wird gemessen … – Details anzeigen"',
    );
    // The bars and the state word are one button that opens the connection
    // at a glance, not the dialog; the place stays the way to the channel.
    const status =
      /<button[^>]*class="voice-session-status"[^>]*>(.*?)<\/button>/.exec(
        render(),
      );
    expect(status?.[0]).toContain(
      'aria-haspopup="dialog" aria-expanded="false"',
    );
    expect(status?.[1]).toContain('class="voice-quality-bars"');
    expect(status?.[1]).toContain("<strong>Verbunden</strong>");
    expect(status?.[1]).not.toContain("Zocken");
    expect(render()).toMatch(
      /<a [^>]*><span>Zocken · Spieleabend<\/span><\/a>/,
    );
    fixture.voice.connection = "connecting";
    expect(render()).toMatch(
      /class="voice-session-status"[^>]*>.*<strong>Verbinde …<\/strong><\/button>/,
    );
    fixture.voice.connection = "failed";
    expect(render()).toContain("Verbindung verloren");
    expect(render()).toContain("Erneut versuchen");
  });
  it("leaves the settings out of the call bar", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      channelName: "Zocken",
      connection: "connected",
    });
    const html = renderToStaticMarkup(<VoiceSessionControls />);
    expect(html).not.toContain("Anrufeinstellungen");
    for (const label of ["Stummschalten", "Taubschalten", "Verlassen"])
      expect(control(html, label)).not.toBeNull();
  });
  // GEL-515 (F20): the volumes are the headset arrow's alone.
  it("leaves the call's volumes out of the connection popover", () => {
    const html = renderToStaticMarkup(<ConnectionDetails onDone={() => {}} />);
    expect(html).not.toContain("Lautstärke");
    expect(html).not.toContain('type="range"');
    expect(control(html, "Live-Ton stummschalten")).toBeNull();
    // Totals first, then the ways on.
    const order = ["Du sendest", "Einstellungen", "Alle Details"];
    const at = order.map((text) => html.indexOf(text));
    expect(at.every((index) => index >= 0)).toBe(true);
    expect([...at].sort((a, b) => a - b)).toEqual(at);
  });
  it("offers a lost call again after the session left it", () => {
    Object.assign(fixture.voice, {
      status: "idle",
      connection: "failed",
      lostCall: {
        serverId: "a",
        channelId: "stage",
        channelName: "Zocken",
        cause: "connectionLost",
      },
    });
    const html = renderToStaticMarkup(<VoiceSessionControls />);
    expect(html).toContain("Verbindung verloren");
    expect(html).toContain("Zocken");
    expect(html).toContain("Erneut versuchen");
    expect(control(html, "Schließen")).not.toBeNull();
    expect(html).not.toContain("Verlassen");
    expect(html).not.toContain("Wiedergabe-Lautstärke");
    expect(html).not.toContain("Alle Details");
  });
  it.each([
    ["serverDown", true],
    ["networkBlocked", true],
    ["seatConflict", false],
  ] as const)(
    "GEL-237: a call lost as %s offers the diagnostics: %s",
    (cause, offered) => {
      Object.assign(fixture.voice, {
        status: "idle",
        connection: "failed",
        lostCall: {
          serverId: "a",
          channelId: "stage",
          channelName: "Zocken",
          cause,
        },
      });
      const html = renderToStaticMarkup(<VoiceSessionControls />);
      expect(html.includes("Alle Details")).toBe(offered);
      expect(html).toContain("Erneut versuchen");
    },
  );
  it("announces joining, trouble and leaving once", () => {
    const at = (
      status: "idle" | "joined",
      connection: VoiceState["connection"],
      channelName: string | null = "Zocken",
    ) => ({ status, connection, channelName });
    expect(
      callAnnouncement(at("idle", "idle"), at("joined", "connecting")),
    ).toBeNull();
    expect(
      callAnnouncement(at("joined", "connecting"), at("joined", "connected")),
    ).toBe("Mit Zocken verbunden");
    expect(
      callAnnouncement(at("joined", "connected"), at("joined", "reconnecting")),
    ).toBe("Verbindung wird wiederhergestellt");
    expect(
      callAnnouncement(at("joined", "reconnecting"), at("joined", "connected")),
    ).toBe("Verbindung wiederhergestellt");
    expect(
      callAnnouncement(
        at("joined", "connected"),
        at("joined", "connected", "Quatschecke"),
      ),
    ).toBe("Mit Quatschecke verbunden");
    expect(
      callAnnouncement(at("joined", "connected"), at("idle", "idle")),
    ).toBe("Getrennt");
    expect(
      callAnnouncement(at("joined", "reconnecting"), at("idle", "failed")),
    ).toBe("Verbindung verloren");
    expect(
      callAnnouncement(at("idle", "failed"), at("idle", "idle")),
    ).toBeNull();
  });
  it("shows a playback action while blocked and hides it while deafened", () => {
    fixture.voice.playbackBlocked = true;
    expect(renderToStaticMarkup(<VoiceSessionControls />)).toContain(
      "Ton starten",
    );
    fixture.voice.deafened = true;
    expect(renderToStaticMarkup(<VoiceSessionControls />)).not.toContain(
      "Ton starten",
    );
  });

  it("rings whoever speaks in the joined room, never a muted member", () => {
    fixture.live = {};
    fixture.roster = {
      a: {
        alice: { channelId: "stage", muted: false, deafened: false },
        bob: { channelId: "stage", muted: true, deafened: false },
        carol: { channelId: "stage", muted: false, deafened: false },
      },
    };
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      muted: true,
      participants: { alice: { pubs: ["v"] } },
      remote: { alice: { v: stream } },
    });
    fixture.speaking = {
      call: "a/stage",
      users: { alice: true, bob: true, self: true },
    };
    const members = ["alice", "bob", "carol"].map((id) => ({
      user_id: id,
      name: id[0]!.toUpperCase() + id.slice(1),
      username: id,
      avatar_url: null,
      nickname: null,
      server_avatar_url: null,
      joined_at: "",
      deactivated: false,
      bot: false,
      role: "member",
    }));
    const html = renderToStaticMarkup(
      <VoiceRoom
        server={{ ...server, members } as unknown as ServerDetail}
        channelId="stage"
        channelName="Stage"
      />,
    );
    const tiles = html.match(/<li class="voice-room-participant[^"]*"/g);
    // alice's camera on the stage; bob (muted), carol, and the own seat
    // (muted here) under it.
    expect(tiles).toEqual([
      '<li class="voice-room-participant is-speaking has-video voice-stage-item"',
      '<li class="voice-room-participant"',
      '<li class="voice-room-participant"',
      '<li class="voice-room-participant"',
    ]);
    expect(html).toContain("Spricht");
    // Alice's camera is her entry and carries the one ring; her volume is
    // a press away on it, her marks in the label with her name.
    expect(html).not.toContain("gel-avatar-lg is-speaking");
    expect(html).toContain('aria-label="Optionen für Alice"');
    expect(html).toMatch(
      /has-video voice-stage-item"(?:(?!<\/li>).)*<span class="voice-room-participant-text"><span class="voice-room-participant-marks">/,
    );
    expect(html).toContain('aria-label="Ohne Kamera"');
    expect(html).toMatch(
      /<li class="voice-room-participant is-speaking has-video voice-stage-item"(?:(?!<\/li>).)*data-source="source-from-a" data-speaking="true"/,
    );

    // Another room of the same server shows no levels of this call.
    const other = renderToStaticMarkup(
      <VoiceRoom
        server={{ ...server, members } as unknown as ServerDetail}
        channelId="other"
        channelName="Other"
      />,
    );
    expect(other).not.toContain("is-speaking");

    fixture.server = { ...server, members } as unknown as ServerDetail;
    const dock = renderToStaticMarkup(<VoiceSessionControls />);
    expect(dock).toContain('class="voice-session-people"');
    expect(dock.match(/is-speaking/g)).toHaveLength(1);
  });

  it("keeps everyone's volume one press away on the room's cards", () => {
    fixture.live = {};
    const members = ["alice", "bob"].map((id) => ({
      user_id: id,
      name: id[0]!.toUpperCase() + id.slice(1),
      username: id,
      avatar_url: null,
      nickname: null,
      server_avatar_url: null,
      joined_at: "",
      deactivated: false,
      bot: false,
      role: "member",
    }));
    const room = () =>
      renderToStaticMarkup(
        <VoiceRoom
          server={{ ...server, members } as unknown as ServerDetail}
          channelId="stage"
          channelName="Stage"
        />,
      );
    fixture.roster = {
      a: {
        alice: { channelId: "stage", muted: false, deafened: false },
        bob: { channelId: "stage", muted: false, deafened: false },
      },
    };
    useUserVolumes.getState().setVolume("bob", 0.7);
    try {
      const html = room();
      expect(html).toContain("Alice und Bob sind da.");
      expect(html.match(/<li class="voice-room-participant"/g)).toHaveLength(2);
      // The cards before joining: a status line each and a free seat.
      expect(html.match(/>Im Raum</g)).toHaveLength(2);
      expect(html.match(/<li class="voice-room-seat"/g)).toHaveLength(1);
      expect(html).toContain('aria-label="Optionen für Alice"');
      expect(html).toContain('aria-label="Optionen für Bob"');
      // Bob is quieter here: the card says so.
      expect(html).toMatch(
        /class="voice-room-volume-chip"[^>]*><span class="sr-only">Lautstärke <\/span>70 %/,
      );
      expect(html.match(/voice-room-volume-chip/g)).toHaveLength(1);
      expect(html).toContain('title="Lokale Lautstärke"');

      // In the call the way in and the free seat are gone.
      Object.assign(fixture.voice, {
        status: "joined",
        serverId: "a",
        channelId: "stage",
      });
      const inside = room();
      expect(inside).not.toContain("Beitreten");
      expect(inside).not.toContain("voice-room-seat");
    } finally {
      resetUserVolumesForTests();
    }
  });

  it("shows on every card what a moderator closed, apart from the person's own mute (GEL-145)", () => {
    fixture.live = {};
    const members = ["alice", "bob", "cara"].map((id) => ({
      user_id: id,
      name: id[0]!.toUpperCase() + id.slice(1),
      username: id,
      avatar_url: null,
      nickname: null,
      server_avatar_url: null,
      joined_at: "",
      deactivated: false,
      bot: false,
      role: "member",
    }));
    fixture.roster = {
      a: {
        alice: { channelId: "stage", muted: true, deafened: false },
        bob: {
          channelId: "stage",
          muted: false,
          deafened: false,
          modMuted: true,
        },
        cara: {
          channelId: "stage",
          muted: false,
          deafened: false,
          modDeafened: true,
        },
      },
    };
    const html = renderToStaticMarkup(
      <VoiceRoom
        server={{ ...server, members } as unknown as ServerDetail}
        channelId="stage"
        channelName="Stage"
      />,
    );
    const status = [
      ...html.matchAll(/class="voice-room-participant-status">([^<]*)</g),
    ].map((match) => match[1]);
    expect(status).toEqual([
      "Stumm",
      "Von einem Moderator stummgeschaltet",
      "Von einem Moderator taub geschaltet",
    ]);
    expect(html).toContain('title="Von einem Moderator stummgeschaltet"');
    expect(html).toContain('title="Von einem Moderator taub geschaltet"');
    expect(html.match(/voice-state-icons-moderator/g)).toHaveLength(2);
  });

  it("brings people in from the call, alone or not (GEL-202)", () => {
    fixture.live = {};
    const lounge = {
      ...server,
      channels: [{ id: "stage", kind: "voice", audio_quality: "standard" }],
      permissions: ["join_voice"],
    } as unknown as ServerDetail;
    const page = (of: ServerDetail = lounge) =>
      renderToStaticMarkup(
        <VoiceRoom server={of} channelId="stage" channelName="Stage" />,
      );
    // Who rings sits in the channel.
    expect(page()).not.toContain("Leute holen");

    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
    });
    const entry = /<button[^>]*>(?:<svg.*?<\/svg>)?<span[^>]*>Leute holen</;
    expect(page()).toMatch(entry);
    fixture.roster = {
      a: { alice: { channelId: "stage", muted: false, deafened: false } },
    };
    expect(page()).toMatch(entry);
    // On a phone its icon stands in the header.
    fixture.width = 390;
    expect(page()).toContain('aria-label="Leute holen"');
    fixture.width = null;
    // The dialog does not hang on the button: whoever its link brings in
    // must not close it under the hand that copies the link.
    expect(page()).toContain('data-invite-dialog="closed"');
  });

  it("puts the people on the stage in a call without pictures", () => {
    fixture.live = {};
    const members = ["alice", "bob"].map((id) => ({
      user_id: id,
      name: id[0]!.toUpperCase() + id.slice(1),
      username: id,
      avatar_url: null,
      nickname: null,
      server_avatar_url: null,
      joined_at: "",
      deactivated: false,
      bot: false,
      role: "member",
    }));
    fixture.roster = {
      a: {
        alice: { channelId: "stage", muted: false, deafened: false },
        bob: { channelId: "stage", muted: true, deafened: false },
      },
    };
    fixture.speaking = { call: "a/stage", users: { alice: true } };
    const page = () =>
      renderToStaticMarkup(
        <VoiceRoom
          server={{ ...server, members } as unknown as ServerDetail}
          channelId="stage"
          channelName="Stage"
        />,
      );

    // Before joining: the cards, as shipped.
    const outside = page();
    expect(outside).not.toContain("data-stage");
    expect(outside).toContain('aria-label="Teilnehmer im Sprachkanal"');

    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
    });
    const html = page();
    expect(html).toMatch(/<section class="voice-room"[^>]*data-stage="people"/);
    expect(html).toContain(
      '<div class="voice-people"><ul class="voice-stage" aria-label="Bühne" data-view="people">',
    );
    expect(html).not.toContain("voice-room-participants");
    // Every occupant a tile, in the roster's order, the own one too; before
    // the first measure each is small, its avatar 36 pixels.
    expect(
      html.match(/<li class="voice-room-participant[^"]*"[^>]*>/g),
    ).toEqual([
      '<li class="voice-room-participant is-speaking is-fill is-small voice-stage-item" style="--person-avatar:36px">',
      '<li class="voice-room-participant is-fill is-small voice-stage-item" style="--person-avatar:36px">',
      '<li class="voice-room-participant is-fill is-small voice-stage-item" style="--person-avatar:36px">',
    ]);
    expect(html).toContain("gel-avatar-lg is-speaking");
    expect(html).toContain(">Spricht<");
    expect(html).toContain(">Stumm<");
    expect(html).toContain(">Im Raum<");
    expect(html).toContain('<span class="voice-room-self"> (du)</span>');
    // Volume and profile stay a press away.
    expect(html).toContain('aria-label="Optionen für Alice"');
    expect(html).toContain('aria-label="Profil von Bob"');

    // A picture brings the pictures' stage back.
    fixture.voice.participants = { alice: { pubs: ["v"] } };
    fixture.voice.remote = { alice: { v: stream } };
    const camera = page();
    expect(camera).not.toContain('data-view="people"');
    expect(camera).not.toContain("is-fill");
    expect(camera).toMatch(/<section class="voice-room"[^>]*data-stage="true"/);

    // Alone in the call: the shipped card.
    fixture.voice.participants = {};
    fixture.voice.remote = {};
    fixture.roster = {};
    const alone = page();
    expect(alone).not.toContain("data-stage");
    expect(alone).toContain('aria-label="Teilnehmer im Sprachkanal"');
  });

  it("says who watches a Live: on its caption, in Fokus's row and on the own Live's button (#521)", () => {
    const people = [
      ["self", "Lena"],
      ["jonas", "Jonas"],
      ["mira", "Mira"],
      ["tom", "Tom"],
    ].map(([user_id, name]) => ({
      user_id,
      name,
      username: name.toLowerCase(),
      avatar_url: null,
      nickname: null,
      server_avatar_url: null,
      joined_at: "",
      deactivated: false,
      bot: false,
      role: "member",
      role_ids: [],
    }));
    const home = { ...server, members: people } as unknown as ServerDetail;
    fixture.live = { a: { sofa: { jonas: { s: true } } } };
    fixture.roster = {
      a: Object.fromEntries(
        ["self", "jonas", "mira", "tom"].map((id) => [
          id,
          { channelId: "sofa", muted: false, deafened: false },
        ]),
      ),
    };
    // Mira's watch comes from the gateway, the own one from local state.
    fixture.watches = { a: { sofa: { mira: ["jonas"], tom: [] } } };
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "sofa",
      channelName: "Sofa",
      participants: { jonas: { pubs: ["s"] } },
      remote: { jonas: { s: stream } },
      sourceSubscriptions: { jonas: { s: true } },
    });
    const html = renderToStaticMarkup(
      <VoiceRoom server={home} channelId="sofa" channelName="Sofa" />,
    );
    // The caption: the owner's name and the count, a button for the list.
    expect(html).toContain('data-caption="Jonas"');
    expect(html).toMatch(
      /<button type="button" class="voice-live-count" aria-label="2 schauen zu – Liste anzeigen" aria-haspopup="dialog" aria-expanded="false">/,
    );
    // Fokus's row: live, watching the Live in front, or the state.
    expect(html).toContain('data-view="fokus"');
    const status = (name: string) =>
      new RegExp(
        `${name}(?:(?!</li>).)*<span class="voice-room-participant-status([^"]*)">(?:<svg(?:(?!</svg>).)*</svg>)?([^<]*)</span>`,
      )
        .exec(html)
        ?.slice(1);
    expect(status("Lena")).toEqual([" is-watching", "Schaut zu"]);
    expect(status("Jonas")).toEqual([" is-live", "Ist live"]);
    expect(status("Mira")).toEqual([" is-watching", "Schaut zu"]);
    expect(status("Tom")).toEqual(["", "Im Raum"]);

    // The own Live: its button counts who watches, still "Live gehen".
    fixture.watches = { a: { sofa: { jonas: ["self"], mira: ["self"] } } };
    Object.assign(fixture.voice, {
      participants: {},
      remote: {},
      sourceSubscriptions: {},
      sharing: true,
    });
    const bar = renderToStaticMarkup(<VoiceControls canLive server={home} />);
    expect(control(bar, "Live gehen")).toContain('aria-pressed="true"');
    expect(control(bar, "Live gehen")).toContain('aria-haspopup="dialog"');
    expect(bar).toMatch(
      /<span class="voice-control-watchers"><svg(?:(?!<\/svg>).)*<\/svg>2<\/span>/,
    );
  });
});
