import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { ServerDetail } from "../servers/types.ts";

const session = vi.hoisted(() => ({ joinVoice: vi.fn() }));
// GEL-145: what a moderator's entries ask the server.
const moderation = vi.hoisted(() => ({
  muteVoice: vi.fn(async () => ({ muted: true, deafened: false })),
  moveVoice: vi.fn(async () => null),
  disconnectVoice: vi.fn(async () => null),
  voiceDestinations: vi.fn(async () => ({ channel_ids: ["sofa", "stage"] })),
}));
// GEL-202: whom the server lets the user ring, and the ring itself.
const ringing = vi.hoisted(() => ({
  ringCandidates: vi.fn<typeof import("../servers/api.ts").ringCandidates>(),
  ringMember: vi.fn<typeof import("../servers/api.ts").ringMember>(),
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  ...moderation,
  ...ringing,
}));
vi.mock("./session.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./session.ts")>()),
  joinVoice: session.joinVoice,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: ReactNode }) => <a>{children}</a>,
  useNavigate: () => () => Promise.resolve(),
}));

import "../index.css";
import "./room.css";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { useConfirm } from "../components/confirm.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { queryClient, setQueryScope } from "../queryClient.ts";
import { serverKeys } from "../servers/queries.ts";
import { applyVoiceJoin, resetVoiceRoster } from "./roster.ts";
import { useVoice } from "./session.ts";
import { IDLE_VOICE } from "./voiceStore.ts";
import { useRinging } from "./ringing.ts";
import { VoiceRoom } from "./VoiceRoom.tsx";
import { signIn } from "../auth/session.testing.ts";
import { fakeUser } from "../auth/user.testing.ts";

beforeEach(() => session.joinVoice.mockClear());

const server = (permissions: string[]) =>
  ({
    id: "s1",
    name: "Spieleabend",
    role: "member",
    permissions,
    members: [],
    roles: [],
    emoji: [],
    welcome: null,
    directory_join_mode: null,
    channel_notices: [],
    forums: true,
    rules: null,
    channels: [],
    categories: [],
  }) as unknown as ServerDetail;

/** The page of a channel, as tall as a window leaves it. */
const PAGE = {
  className: "lr-channel-content",
  style: { display: "flex", flexDirection: "column", height: 600 },
} as const;

const room = (permissions: string[], width?: number) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <div data-testid="page" {...PAGE} style={{ ...PAGE.style, width }}>
        <VoiceRoom
          server={server(permissions)}
          channelId="sofa"
          channelName="Sofa"
        />
      </div>
    </QueryClientProvider>,
  );

/** The user's own free place on the stage. */
const place = (container: Element) =>
  container.querySelector<HTMLElement>(".voice-person.is-free button");

describe("the own place in a voice channel before joining", () => {
  it('joins as "Beitreten" does', async () => {
    const screen = await room(["join_voice"]);
    await expect.element(screen.getByText("Dein Platz")).toBeVisible();
    await userEvent.click(place(screen.container)!);
    expect(session.joinVoice.mock.calls).toEqual([
      [{ serverId: "s1", channelId: "sofa", channelName: "Sofa" }],
    ]);
  });

  it("leaves the keyboard and screen readers the one way in", async () => {
    const screen = await room(["join_voice"]);
    // One button of that name (strict: more than one throws).
    const join = screen.getByRole("button", { name: "Beitreten", exact: true });
    await expect.element(join).toBeVisible();
    expect(place(screen.container)!.closest("[aria-hidden]")).not.toBeNull();
    const reached: (Element | null)[] = [];
    do {
      await userEvent.keyboard("{Tab}");
      reached.push(document.activeElement);
    } while (
      screen.container.contains(document.activeElement) &&
      reached.length < 20
    );
    expect(reached).toContain(join.element());
    expect(reached).not.toContain(place(screen.container));
  });

  it("is not there without the permission to join", async () => {
    const screen = await room([]);
    await expect
      .element(screen.getByText("Dir fehlt das Recht für Sprachkanäle."))
      .toBeVisible();
    expect(place(screen.container)).toBeNull();
    expect(
      screen.getByRole("button", { name: "Beitreten" }).elements(),
    ).toEqual([]);
  });
});

// GEL-84: a member who may join but not speak joins to listen.
describe("joining a voice channel without speak", () => {
  it("offers the way in with the microphone muted and locked", async () => {
    const screen = await room(["join_voice"]);
    await expect
      .element(screen.getByRole("button", { name: "Beitreten" }))
      .toBeVisible();
    const mute = screen.getByRole("button", { name: "Stummschalten" });
    await expect.element(mute).toHaveAttribute("aria-pressed", "true");
    await expect.element(mute).toHaveAttribute("aria-disabled", "true");
    await expect
      .element(mute)
      .toHaveAccessibleDescription(
        "Du darfst auf diesem Server nicht sprechen.",
      );
  });

  // GEL-92: the channel lets only some roles speak.
  it("locks the microphone where only other roles speak here, and names them", async () => {
    const detail = {
      ...server(["join_voice", "speak"]),
      roles: [{ id: "r-mod", name: "Moderation", position: 0 }],
      channels: [{ id: "sofa", send_limited: true, send_role_ids: ["r-mod"] }],
    } as unknown as ServerDetail;
    const screen = await render(
      <QueryClientProvider client={new QueryClient()}>
        <VoiceRoom server={detail} channelId="sofa" channelName="Sofa" />
      </QueryClientProvider>,
    );
    const mute = screen.getByRole("button", { name: "Stummschalten" });
    await expect.element(mute).toHaveAttribute("aria-disabled", "true");
    await expect
      .element(mute)
      .toHaveAccessibleDescription("Nur Moderation können hier sprechen.");
  });

  it("leaves the microphone to the user where they may speak", async () => {
    const screen = await room(["join_voice", "speak"]);
    const mute = screen.getByRole("button", { name: "Stummschalten" });
    await expect.element(mute).toHaveAttribute("aria-pressed", "false");
    await expect.element(mute).not.toHaveAttribute("aria-disabled");
  });
});

// Design review F21 (GEL-512): the way in stays where it is when the chat
// opens beside the stage.
describe("the way into an empty voice channel", () => {
  it("stays in place however narrow the stage", async () => {
    await page.viewport(1280, 800);
    const screen = await room(["join_voice"], 744);
    const join = screen.getByRole("button", { name: "Beitreten", exact: true });
    await expect.element(join).toBeVisible();
    const top = () => join.element().getBoundingClientRect().top;
    const wide = top();
    (screen.getByTestId("page").element() as HTMLElement).style.width = "468px";
    await expect
      .poll(() => join.element().getBoundingClientRect().right)
      .toBeLessThanOrEqual(468);
    expect(top()).toBe(wide);
  });
});

// GEL-304: the account already sits in a voice channel on another device.
describe('"Beitreten" while the account is in a call on another device', () => {
  beforeEach(() => {
    signIn("u-self", "Self");
    setQueryScope("u-self", scopeGeneration());
    queryClient.setQueryData(
      serverKeys.detail("u-self", scopeGeneration(), "s1"),
      {
        ...server(["join_voice"]),
        channels: [{ id: "lounge", name: "Lounge" }],
      },
    );
    applyVoiceJoin("s1", "u-self", "lounge");
  });
  afterEach(() => {
    resetVoiceRoster();
    queryClient.clear();
    setQueryScope(null, 0);
    useConfirm.setState({ pending: null });
    useSession.setState({ status: "unknown", user: null });
  });

  const SOFA = { serverId: "s1", channelId: "sofa", channelName: "Sofa" };

  it("asks, then moves the call here, joins as well, or does nothing", async () => {
    for (const [choice, joins] of [
      ["Hierher wechseln", [[{ ...SOFA, takeOver: true }]]],
      ["Zusätzlich beitreten", [[{ ...SOFA, takeOver: false }]]],
      ["Abbrechen", []],
    ] as const) {
      session.joinVoice.mockClear();
      const screen = await render(
        <QueryClientProvider client={new QueryClient()}>
          <VoiceRoom
            server={server(["join_voice"])}
            channelId="sofa"
            channelName="Sofa"
          />
          <ConfirmHost />
        </QueryClientProvider>,
      );
      await userEvent.click(
        screen.getByRole("button", { name: "Beitreten", exact: true }),
      );
      const dialog = screen.getByRole("alertdialog", {
        name: "Anruf auf einem anderen Gerät: Lounge",
      });
      await expect.element(dialog).toBeVisible();
      for (const name of [
        "Hierher wechseln",
        "Zusätzlich beitreten",
        "Abbrechen",
      ])
        await expect
          .element(dialog.getByRole("button", { name }))
          .toBeVisible();
      // Nothing joins while the question is open.
      expect(session.joinVoice).not.toHaveBeenCalled();

      await userEvent.click(dialog.getByRole("button", { name: choice }));
      await vi.waitFor(() => expect(useConfirm.getState().pending).toBeNull());
      await vi.waitFor(() =>
        expect(session.joinVoice.mock.calls, choice).toEqual(joins),
      );
      await screen.unmount();
    }
  });
});

// GEL-145: a moderator acts on someone in the call from their menu, as far
// as kick and ban reach: `moderate_members` and a rank above theirs.
describe("a moderator's entries in a participant's menu", () => {
  const SELF = fakeUser("u-self", "Self");
  const person = (user_id: string, name: string, role_ids: string[]) => ({
    user_id,
    name,
    username: name.toLowerCase(),
    avatar_url: null,
    joined_at: "",
    deactivated: false,
    bot: false,
    role: "member",
    role_ids,
  });
  const detail = (permissions: string[]) =>
    ({
      ...server(permissions),
      owner_id: "u-owner",
      roles: [{ id: "r-mod", name: "Moderation", position: 0 }],
      members: [
        person("u-self", "Self", ["r-mod"]),
        person("bob", "Bob", []),
        person("cara", "Cara", ["r-mod"]),
      ],
      channels: [
        { id: "sofa", name: "Sofa", kind: "voice" },
        { id: "stage", name: "Bühne", kind: "voice" },
      ],
    }) as unknown as ServerDetail;
  const inCall = (permissions: string[]) =>
    render(
      <QueryClientProvider client={new QueryClient()}>
        <div {...PAGE}>
          <VoiceRoom
            server={detail(permissions)}
            channelId="sofa"
            channelName="Sofa"
          />
        </div>
      </QueryClientProvider>,
    );

  beforeEach(() => {
    for (const mock of Object.values(moderation)) mock.mockClear();
    useSession.setState({ status: "authenticated", user: SELF });
    applyVoiceJoin("s1", "bob", "sofa");
    applyVoiceJoin("s1", "cara", "sofa");
    useVoice.setState({
      ...IDLE_VOICE,
      status: "joined",
      serverId: "s1",
      channelId: "sofa",
      channelName: "Sofa",
    });
  });
  afterEach(() => {
    useVoice.setState({ ...IDLE_VOICE });
    resetVoiceRoster();
    useSession.setState({ status: "unknown", user: null });
  });

  it("offers them on someone ranked below, and acts on the server", async () => {
    const screen = await inCall(["join_voice", "moderate_members"]);
    await userEvent.click(
      screen.getByRole("button", { name: "Optionen für Bob" }),
    );
    const menu = screen.getByRole("menu", { name: "Bob" });
    await userEvent.click(menu.getByRole("menuitem", { name: "Moderieren" }));
    for (const name of [
      "Für alle stummschalten",
      "Für alle taub schalten",
      "Trennen",
    ])
      await expect.element(menu.getByRole("menuitem", { name })).toBeVisible();
    // The channels to move to, without the one Bob is in.
    const move = menu.getByRole("menuitem", { name: "Verschieben nach …" });
    await userEvent.click(move);
    await expect
      .element(menu.getByRole("menuitem", { name: "Bühne" }))
      .toBeVisible();
    expect(menu.getByRole("menuitem", { name: "Sofa" }).elements()).toEqual([]);
    expect(moderation.voiceDestinations.mock.calls[0]?.slice(0, 2)).toEqual([
      "s1",
      "bob",
    ]);

    // The head of the second level leads back.
    await userEvent.click(move);
    await userEvent.click(
      menu.getByRole("menuitem", { name: "Für alle stummschalten" }),
    );
    expect(moderation.muteVoice.mock.calls).toEqual([
      ["s1", "bob", { muted: true }],
    ]);
  });

  it("never offers them on an equal, without moderate_members, or on oneself", async () => {
    for (const [permissions, name] of [
      [["join_voice", "moderate_members"], "Cara"],
      [["join_voice"], "Bob"],
    ] as const) {
      const screen = await inCall([...permissions]);
      await userEvent.click(
        screen.getByRole("button", { name: `Optionen für ${name}` }),
      );
      const menu = screen.getByRole("menu", { name });
      await expect
        .element(menu.getByRole("menuitem", { name: "Profil", exact: true }))
        .toBeVisible();
      expect(
        menu.getByRole("menuitem", { name: "Moderieren" }).elements(),
        `${name} with ${permissions.join(", ")}`,
      ).toEqual([]);
      // The own card has no menu at all.
      expect(
        screen.getByRole("button", { name: "Optionen für Self" }).elements(),
      ).toEqual([]);
      await screen.unmount();
    }
    expect(moderation.voiceDestinations).not.toHaveBeenCalled();
  });
});

describe('"Mitglieder anrufen" in the call (GEL-202)', () => {
  const member = (user_id: string, name: string) => ({
    user_id,
    name,
    username: name.toLowerCase(),
    avatar_url: null,
    joined_at: "",
    deactivated: false,
    bot: false,
    role: "member",
    role_ids: [],
  });
  const lounge = {
    ...server(["join_voice", "create_invites"]),
    members: ["Ada", "Bob", "Cara", "Dora"].map((name) =>
      member(name.toLowerCase(), name),
    ),
    channels: [
      { id: "sofa", name: "Sofa", kind: "voice", audio_quality: "standard" },
    ],
  } as unknown as ServerDetail;

  beforeEach(() => {
    applyVoiceJoin("s1", "ada", "sofa");
    useVoice.setState({
      ...IDLE_VOICE,
      status: "joined",
      serverId: "s1",
      channelId: "sofa",
      channelName: "Sofa",
    });
  });
  afterEach(() => {
    useVoice.setState({ ...IDLE_VOICE });
    useRinging.setState({ channelId: null });
    resetVoiceRoster();
  });

  it("finds José for a search without the accent (GEL-961)", async () => {
    ringing.ringCandidates.mockResolvedValue({
      members: [{ user_id: "pepe" }, { user_id: "bob" }],
    });
    const jose = { ...member("pepe", "José"), username: "pepe" };
    const screen = await render(
      <QueryClientProvider client={new QueryClient()}>
        <div {...PAGE}>
          <VoiceRoom
            server={{ ...lounge, members: [...lounge.members, jose] } as never}
            channelId="sofa"
            channelName="Sofa"
          />
        </div>
      </QueryClientProvider>,
    );
    await userEvent.click(
      screen.getByRole("button", { name: "Mitglieder anrufen" }),
    );
    const dialog = screen.getByRole("dialog", { name: "Mitglieder anrufen" });
    const options = dialog.getByRole("option");
    await expect.poll(() => options.elements()).toHaveLength(2);
    await userEvent.fill(dialog.getByRole("combobox"), "jose");
    await expect.poll(() => options.elements()).toHaveLength(1);
    await expect.element(options).toHaveTextContent("JJosé");
  });

  it("lists whom the server names, and shows who was asked", async () => {
    // The server's list: Dora may not join. Who is rung waits.
    let rows: { user_id: string; retry_after?: number }[] = [
      { user_id: "cara" },
      { user_id: "bob" },
    ];
    ringing.ringCandidates.mockImplementation(async () => ({ members: rows }));
    ringing.ringMember.mockImplementation(async (_, userId) => {
      rows = rows.map((row) =>
        row.user_id === userId ? { ...row, retry_after: 120 } : row,
      );
      return null;
    });
    const screen = await render(
      <QueryClientProvider client={new QueryClient()}>
        <div {...PAGE}>
          <VoiceRoom server={lounge} channelId="sofa" channelName="Sofa" />
        </div>
      </QueryClientProvider>,
    );
    await userEvent.click(
      screen.getByRole("button", { name: "Mitglieder anrufen" }),
    );
    const dialog = screen.getByRole("dialog", { name: "Mitglieder anrufen" });
    const options = dialog.getByRole("option");
    await expect.poll(() => options.elements()).toHaveLength(2);
    expect(options.elements().map((row) => row.textContent)).toEqual([
      "BBob",
      "CCara",
    ]);

    await userEvent.click(dialog.getByRole("option", { name: "Bob" }));
    await expect
      .element(dialog.getByRole("option", { name: "Bob Angefragt" }))
      .toHaveAttribute("aria-disabled", "true");
    await userEvent.click(
      dialog.getByRole("option", { name: "Bob Angefragt" }),
      {
        force: true,
      },
    );
    expect(ringing.ringMember.mock.calls).toEqual([["sofa", "bob"]]);

    // He comes: the list is without him at once.
    rows = [{ user_id: "cara" }];
    applyVoiceJoin("s1", "bob", "sofa");
    await expect.poll(() => options.elements()).toHaveLength(1);

    await userEvent.fill(dialog.getByRole("combobox"), "x");
    await expect
      .element(dialog.getByText("Niemand gefunden für „x“."))
      .toBeVisible();
    // Whoever is not in the server yet comes by link.
    await userEvent.click(
      dialog.getByRole("button", { name: "Per Link einladen" }),
    );
    await expect.poll(() => dialog.elements()).toHaveLength(0);
  });
});
