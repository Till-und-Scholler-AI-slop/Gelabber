import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ComponentProps, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Conversation } from "../dms/types.ts";
import { formatUntil } from "../i18n/format.ts";
import { htmlText } from "../html.testing.ts";
import { useLocale } from "../i18n/locale.ts";
import type { ServerDetail } from "../servers/types.ts";
import type { VoiceFlags } from "./roster.ts";
import type { VoiceState } from "./session.ts";
import { IDLE_VOICE } from "./voiceStore.ts";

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
  renewLiveSeat: vi.fn(),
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
// A bubble hangs over the bar in the page's body; a static render has none.
vi.mock("./CallBubble.tsx", () => ({
  CallBubble: ({ text, action }: { text: string; action?: ReactNode }) => (
    <div role="status" data-bubble="">
      {text}
      {action}
    </div>
  ),
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => (
    <a href={to}>{children}</a>
  ),
  // The ways to Settings → Audio (#570) navigate.
  useNavigate: () => () => Promise.resolve(),
  useRouterState: () => false,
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
  useVoiceRoster: Object.assign(
    (select: (state: unknown) => unknown) =>
      select({
        byServer: fixture.roster,
        live: fixture.live,
        watches: fixture.watches,
        calls: {},
      }),
    { subscribe: () => () => {} },
  ),
}));
vi.mock("./speaking.ts", () => ({
  useOwnLevel: () => 0,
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
  VoiceAudioToggles,
  VoiceControls,
} from "../components/VoiceControls.tsx";
import { LiveMenuItems, liveUnavailable } from "./LiveControl.tsx";
import {
  ConnectionDetails,
  VoiceSessionControls,
} from "../components/VoiceSessionControls.tsx";
import { callAnnouncement } from "./callBar.ts";
import { Mixer } from "./Mixer.tsx";
import { resetPushToTalkForTests, usePushToTalk } from "./pushToTalk.ts";
import { resetUserVolumesForTests, useUserVolumes } from "./userVolume.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { fakeMember } from "../servers/fixtures.testing.ts";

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
/** The Live menu, for someone who may go live or not. */
const liveMenu = (canLive = true) =>
  renderToStaticMarkup(
    <LiveMenuItems
      canLive={canLive}
      watchers={0}
      onLevel={() => {}}
      onDone={() => {}}
    />,
  );
/** The names of a menu's entries, in order. */
const entries = (html: string) =>
  [
    ...html.matchAll(
      /<button[^>]*role="menuitem(?:checkbox)?"[^>]*>.*?<span class="shell-menu-label">([^<]*)/g,
    ),
  ].map((match) => match[1]);

const renderRoom = (props: Partial<ComponentProps<typeof VoiceRoom>> = {}) =>
  renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <VoiceRoom
        server={server}
        channelId="stage"
        channelName="Stage"
        {...props}
      />
    </QueryClientProvider>,
  );
/** Everyone's place on the stage, in order: the name, what a screen reader
 * hears about them, the ring of who speaks, and their camera's stream. */
const places = (html: string) =>
  [
    ...html.matchAll(
      /<li class="voice-person ([^"]*)"[^>]*>((?:(?!<\/li>).)*)<\/li>/g,
    ),
  ].map(([, classes, body]) => ({
    name: htmlText(
      /class="voice-person-profile"[^>]*>(.*?)<\/button>/.exec(body!)![1]!,
    ),
    about: /<span class="sr-only">([^<]*)<\/span><\/span>/.exec(body!)![1],
    speaks: classes!.includes("is-speaking"),
    camera: /data-source="([^"]*)"/.exec(body!)?.[1] ?? null,
  }));
const member = (id: string, extra: object = {}) =>
  fakeMember(id, id[0]!.toUpperCase() + id.slice(1), {
    joined_at: "",
    ...extra,
  });
const withMembers = (...ids: string[]) =>
  ({
    ...server,
    members: ids.map((id) => member(id)),
  }) as unknown as ServerDetail;
/** The button that joins, outside the call. */
const JOINS = />Beitreten<\/button>/;

beforeEach(() => {
  fixture.voice = { ...IDLE_VOICE, sourceWatchSupported: true };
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
  it("shows who is live before joining, with no picture, and comes in to watch", () => {
    fixture.roster = {
      a: { alice: { channelId: "stage", muted: false, deafened: false } },
    };
    const html = renderRoom({ server: withMembers("alice") });
    expect(html).toContain(
      '<span class="voice-live-caption-name">Alice</span>',
    );
    expect(places(html)).toMatchObject([
      { name: "Alice", about: "Im Raum · Live" },
    ]);
    // Watching takes coming along.
    expect(html).toContain("Beitreten und zuschauen</button>");
    expect(html).toMatch(JOINS);
    expect(html).not.toContain("data-source=");
  });

  it("puts every Live and everyone in the room on the stage", () => {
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
    const html = renderRoom({ server: withMembers("alice", "bob") });
    // Whoever went live first comes first.
    expect(
      [...html.matchAll(/data-source="([^"]*)"/g)].map((match) => match[1]),
    ).toEqual(["bob-screen", "source-from-a"]);
    expect(places(html).map(({ name, about }) => [name, about])).toEqual([
      ["Rafi (du)", "Im Raum"],
      ["Alice", "Im Raum · Live"],
      ["Bob", "Im Raum · Live"],
    ]);
  });

  it("shows real avatars and a place for self, without fictional activity or capture", () => {
    fixture.live = {};
    fixture.roster = {
      a: {
        alice: { channelId: "stage", muted: true, deafened: false },
        bob: { channelId: "other", muted: false, deafened: false },
      },
    };
    const avatar =
      "/api/avatars/0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60/7c9e6679-7425-40de-944b-e07fc1f90ae7";
    const html = renderRoom({
      server: {
        ...server,
        members: [member("alice", { avatar_url: avatar }), member("bob")],
      },
    });
    expect(html).toContain(avatar);
    expect(places(html)).toEqual([
      { name: "Alice", about: "Stumm", speaks: false, camera: null },
    ]);
    // The own place is free, for the pointer (VoiceRoom.browser.test.tsx);
    // the button says "Beitreten" once, as its visible name.
    expect(html).toContain("Dein Platz");
    expect(html.match(/>Beitreten<\/button>/g)).toHaveLength(1);
    expect(html).not.toContain('aria-label="Beitreten"');
    expect(html).toContain('aria-label="Anrufeinstellungen"');
    expect(html).not.toContain("Bob");
    expect(html).not.toContain("uschauen");
  });

  it("offers the microphone and headset to join with beside Beitreten", () => {
    const room = () => renderRoom();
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
    html = renderRoom({ server: { ...server, permissions: [] } });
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
    const html = renderRoom();
    expect(places(html).map(({ name, about }) => [name, about])).toEqual([
      ["Rafi (du)", "Taub"],
    ]);
    expect(html).not.toContain("Beitreten");
    expect(html).not.toContain('aria-label="Stummschalten"');
    expect(html).not.toContain("Verlassen");
    const controls = renderToStaticMarkup(<VoiceSessionControls />);
    expect(control(controls, "Stummschalten")).toContain('aria-pressed="true"');
    expect(controls).toContain("Verlassen");
  });

  it("draws the channel header: the Lives' line before joining, the view in the call", () => {
    fixture.roster = {
      a: { alice: { channelId: "stage", muted: false, deafened: false } },
    };
    const page = () =>
      renderRoom({
        title: <h1>Stage</h1>,
        hint: <i data-live-pill="" />,
        actions: <i data-members-toggle="" />,
      });
    const header = (html: string) =>
      /<header class="lr-channel-header">(.*?)<\/header>/.exec(html)?.[1] ?? "";

    const outside = page();
    expect(header(outside)).toMatch(/^<h1>Stage<\/h1>.*data-members-toggle/);
    expect(control(header(outside), "Ansicht")).toBeNull();
    expect(outside).toContain("data-live-pill");

    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      participants: { alice: { pubs: ["s"] } },
      remote: { alice: { s: stream } },
    });
    const staged = page();
    expect(control(header(staged), "Ansicht")).toContain(
      'aria-haspopup="menu"',
    );
    expect(header(staged)).toMatch(/Ansicht.*data-members-toggle/);
    expect(staged).not.toContain("data-live-pill");
    useLocale.setState({ locale: "en" });
    try {
      expect(control(header(page()), "View")).not.toBeNull();
    } finally {
      useLocale.setState({ locale: "de" });
    }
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
      renderRoom({ server: { ...withMembers("alice"), id }, channelId });
    const html = render("a");
    // Her Live, and her camera in her place.
    expect(html.match(/data-source="source-from-a"/g)).toHaveLength(2);
    expect(places(html)).toMatchObject([
      { name: "Rafi (du)", camera: null },
      {
        name: "Alice",
        about: "Im Raum · Live · Kamera an",
        camera: "source-from-a",
      },
    ]);
    expect(html).not.toContain("Bildschirm");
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
    const html = renderRoom();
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
    const html = renderRoom({ server: { ...server, permissions: [] } });
    expect(html).not.toContain('aria-label="Beitreten"');
    expect(html).toContain("Dir fehlt das Recht für Sprachkanäle.");
    expect(html).not.toMatch(/zuschauen|Zuschauen/);
  });

  // GEL-113: a timeout says until when in place of "Beitreten".
  it("says until when a timeout keeps the user out", () => {
    const until = new Date(Date.now() + 60 * 60_000).toISOString();
    const html = renderRoom({ server: { ...server, timeout_until: until } });
    expect(html).not.toMatch(/>Beitreten<\/button>/);
    expect(html).toContain(`Du hast eine Auszeit bis ${formatUntil(until)}.`);
    expect(html).not.toContain("Dir fehlt das Recht für Sprachkanäle.");
  });

  // GEL-157: and a new member's waiting period how long it still runs.
  it("says how long a new member still waits in place of Beitreten", () => {
    const until = new Date(Date.now() + 3 * 60_000 - 1_000).toISOString();
    const html = renderRoom({ server: { ...server, waiting_until: until } });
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
    expect(control(html, "Live gehen")).not.toContain("opacity-50");
    expect(html).toContain("Verlassen");
    expect(entries(liveMenu(false))).toContain("Live beenden");
    fixture.voice.sharing = false;
    // Without go_live the button stays in sight and says why it is shut.
    const denied = control(
      renderToStaticMarkup(<VoiceSessionControls />),
      "Live gehen",
    );
    expect(denied).toContain("opacity-50");
    expect(denied).toContain(
      'aria-description="Auf diesem Server darfst du nicht live gehen."',
    );
    expect(liveMenu(false)).toContain(
      "Auf diesem Server darfst du nicht live gehen.",
    );
    fixture.server.permissions = ["go_live"];
    expect(
      control(renderToStaticMarkup(<VoiceSessionControls />), "Live gehen"),
    ).not.toContain("opacity-50");
  });
  it("starts a Live with one press, and opens its menu while live", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      channelName: "Voice A",
    });
    const bar = () => renderToStaticMarkup(<VoiceControls canLive />);
    expect(control(bar(), "Live gehen")).toContain(
      'aria-keyshortcuts="Control+Shift+L"',
    );
    expect(control(bar(), "Live gehen")).not.toContain("aria-haspopup");
    expect(control(bar(), "Live-Einstellungen")).toContain(
      'aria-haspopup="dialog"',
    );
    fixture.voice.sharing = true;
    expect(control(bar(), "Live gehen")).toContain('aria-haspopup="dialog"');
    expect(control(bar(), "Live-Einstellungen")).toBeNull();
  });
  it("offers to join again in the Live menu where the right came after the seat (GEL-234)", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      liveSeat: "outdated",
    });
    expect(entries(liveMenu())).toContain("Neu beitreten");
    expect(entries(liveMenu(false))).not.toContain("Neu beitreten");
    fixture.voice.liveSeat = "renewing";
    expect(entries(liveMenu())).not.toContain("Neu beitreten");
    expect(liveUnavailable(true, "renewing")).toBe(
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
  it("rests the volumes while deafened, and keeps the way to be heard again in reach", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
      deafened: true,
    });
    const html = renderToStaticMarkup(
      <Mixer server={undefined} focusField={false} onClose={() => {}} />,
    );
    const sliders = html.match(/<input[^>]*type="range"[^>]*>/g) ?? [];
    expect(sliders.length).toBeGreaterThan(0);
    for (const slider of sliders) expect(slider).toContain('disabled=""');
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
    expect(camera).toContain("is-on");
    // While live a press opens the menu, with "Live beenden" (#521).
    expect(live).toContain('aria-haspopup="dialog"');
  });
  it("names the microphone in the bar and says when it is closed", () => {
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
    expect(words()).toEqual(["Mikrofon", null]);
    fixture.voice.muted = true;
    expect(words()).toEqual(["Stumm", null]);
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
  it("has the sound and the quality in the Live menu, and while live the watchers and the end", () => {
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
    });
    expect(entries(liveMenu())).toEqual(["Ton mitsenden", "Qualität"]);
    fixture.voice.sharing = true;
    expect(entries(liveMenu())).toEqual([
      "Niemand schaut zu",
      "Ton mitsenden",
      "Qualität",
      "Live beenden",
    ]);
    expect(liveMenu()).not.toMatch(/Go Live|Bildschirm teilen|Teilen/);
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
    expect(render()).toContain(
      "<strong>Verbinde …</strong><span>Zocken</span>",
    );
    expect(render()).not.toContain("voice-quality-bars");
    fixture.voice.connection = "reconnecting";
    expect(render()).toContain("Verbindung wird wiederhergestellt …");
    // Away from a live connection the button names the state it shows,
    // not the last measurement.
    expect(render()).toContain(
      'aria-label="Verbindung wird wiederhergestellt …. Details anzeigen"',
    );
    // A good connection needs no word beside its bars.
    fixture.voice.connection = "connected";
    expect(render()).toContain(
      'aria-label="Wird gemessen …. Details anzeigen"',
    );
    expect(render()).not.toContain("<strong>");
    // The bars open the connection at a glance; the name beside them stays
    // the way to the channel.
    const status =
      /<button[^>]*class="voice-session-status"[^>]*>(.*?)<\/button>/.exec(
        render(),
      );
    expect(status?.[0]).toContain(
      'aria-haspopup="dialog" aria-expanded="false"',
    );
    expect(status?.[1]).toContain('class="voice-quality-bars"');
    expect(render()).toMatch(/<a [^>]*><span>Zocken<\/span><\/a>/);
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
    const html = renderToStaticMarkup(
      <ConnectionDetails onBack={() => {}} onDone={() => {}} />,
    );
    expect(html).not.toContain("Lautstärke");
    expect(html).not.toContain('type="range"');
    expect(control(html, "Live-Ton stummschalten")).toBeNull();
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
    const html = renderRoom({ server: withMembers("alice", "bob", "carol") });
    // Alice's camera is in her place; bob and the own microphone are closed.
    expect(places(html)).toEqual([
      { name: "Rafi (du)", about: "Stumm", speaks: false, camera: null },
      {
        name: "Alice",
        about: "Spricht · Kamera an",
        speaks: true,
        camera: "source-from-a",
      },
      { name: "Bob", about: "Stumm", speaks: false, camera: null },
      { name: "Carol", about: "Im Raum", speaks: false, camera: null },
    ]);
    expect(html).toContain('data-source="source-from-a" data-speaking="true"');

    // Another room of the same server shows no levels of this call.
    const other = renderRoom({
      server: withMembers("alice", "bob", "carol"),
      channelId: "other",
    });
    expect(other).not.toContain("is-speaking");
  });

  it("keeps everyone's volume and profile one press away", () => {
    fixture.live = {};
    fixture.roster = {
      a: {
        alice: { channelId: "stage", muted: false, deafened: false },
        bob: { channelId: "stage", muted: false, deafened: false },
      },
    };
    const room = () => renderRoom({ server: withMembers("alice", "bob") });
    const reachable = (html: string) =>
      ["Optionen für Alice", "Optionen für Bob", "Profil von Bob"].every(
        (label) => control(html, label) !== null,
      );
    expect(reachable(room())).toBe(true);
    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
    });
    const inside = room();
    expect(reachable(inside)).toBe(true);
    // In the call the way in and the free place are gone.
    expect(inside).not.toContain("Beitreten");
    expect(inside).not.toContain("Dein Platz");
    // Bob is muted here: his place says so.
    useUserVolumes.getState().setMuted("bob", true);
    try {
      expect(room()).toContain('title="Stumm für dich"');
    } finally {
      resetUserVolumesForTests();
    }
  });

  it("shows on every card what a moderator closed, apart from the person's own mute (GEL-145)", () => {
    fixture.live = {};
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
    const html = renderRoom({ server: withMembers("alice", "bob", "cara") });
    expect(places(html).map((place) => place.about)).toEqual([
      "Stumm",
      "Von einem Moderator stummgeschaltet",
      "Von einem Moderator taub geschaltet",
    ]);
    // The mark at the circle says it to the mouse.
    expect(html).toContain('title="Von einem Moderator stummgeschaltet"');
    expect(html).toContain('title="Von einem Moderator taub geschaltet"');
  });

  it("brings people in from the call, alone or not (GEL-202)", () => {
    fixture.live = {};
    const lounge = {
      ...server,
      channels: [{ id: "stage", kind: "voice", audio_quality: "standard" }],
      permissions: ["join_voice"],
    } as unknown as ServerDetail;
    const page = (of: ServerDetail = lounge) => renderRoom({ server: of });
    // Who rings sits in the channel.
    expect(page()).not.toContain("Mitglieder anrufen");

    Object.assign(fixture.voice, {
      status: "joined",
      serverId: "a",
      channelId: "stage",
    });
    expect(control(page(), "Mitglieder anrufen")).not.toBeNull();
    fixture.roster = {
      a: { alice: { channelId: "stage", muted: false, deafened: false } },
    };
    expect(control(page(), "Mitglieder anrufen")).not.toBeNull();
    // The dialog does not hang on the button: whoever its link brings in
    // must not close it under the hand that copies the link.
    expect(page()).toContain('data-invite-dialog="closed"');
  });

  it("says who watches a Live: on its caption and on the own Live's button (#521)", () => {
    const people = [
      ["self", "Lena"],
      ["jonas", "Jonas"],
      ["mira", "Mira"],
      ["tom", "Tom"],
    ].map(([user_id, name]) => fakeMember(user_id, name, { joined_at: "" }));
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
    const html = renderRoom({ server: home, channelId: "sofa" });
    // The caption: the owner's name and the count, a button for the list.
    expect(html).toContain('data-caption="Jonas"');
    expect(html).toMatch(
      /<button type="button" class="voice-live-count" aria-label="2 schauen zu. Liste anzeigen" aria-haspopup="dialog" aria-expanded="false">/,
    );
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
