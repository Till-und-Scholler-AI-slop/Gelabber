// GEL-350: what a phone's call offers beyond the call bar: the call view and
// what the system's media controls say.
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: ReactNode }) => <a href="#x">{children}</a>,
  useNavigate: () => () => Promise.resolve(),
  useRouterState: () => false,
}));

import "../index.css";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { VoiceSessionControls } from "../components/VoiceSessionControls.tsx";
import { dmKeys } from "../dms/queries.ts";
import { privacyKey } from "../messages/notificationPrivacy.ts";
import { queryClient, setQueryScope } from "../queryClient.ts";
import { serverKeys } from "../servers/queries.ts";
import { resetVoiceRoster, useVoiceRoster } from "./roster.ts";
import { useVoice } from "./session.ts";
import { useCallMediaMetadata } from "./useCallMediaMetadata.ts";
import { useSpeakingStore } from "./speaking.ts";
import { IDLE_VOICE } from "./voiceStore.ts";

const SELF = "u-self";
const FILE = "00000000-0000-4000-8000-000000000001";
const ICON = `/api/server-icons/${FILE}/${FILE}`;
const AVATAR = `/api/avatars/${FILE}/${FILE}`;

const members = [
  ["u-self", "Ada"],
  ["u-bob", "Bob"],
  ["u-cem", "Cem"],
].map(([user_id, name]) => ({ user_id, name, avatar_url: null, role_ids: [] }));

const scope = () => ({ userId: SELF, generation: scopeGeneration() });
const privacy = (hide_content: boolean) =>
  queryClient.setQueryData(privacyKey(scope()), {
    hide_content,
    reactions: "all",
    live_notices: true,
  });
const join = (serverId: string, channelId: string, channelName: string) =>
  useVoice.setState({
    ...IDLE_VOICE,
    status: "joined",
    connection: "connected",
    serverId,
    channelId,
    channelName,
  });
const bar = () =>
  render(
    <QueryClientProvider client={queryClient}>
      <VoiceSessionControls />
    </QueryClientProvider>,
  );

beforeEach(() => {
  setQueryScope(SELF, scopeGeneration());
  useSession.setState({
    user: { id: SELF, name: "Ada", avatar_url: null } as never,
  });
  queryClient.setQueryData(serverKeys.detail(SELF, scopeGeneration(), "s"), {
    id: "s",
    name: "Spieleabend",
    icon_url: ICON,
    role: "member",
    permissions: ["join_voice", "speak", "camera", "voice_activity"],
    members,
    roles: [],
    channels: [{ id: "c", kind: "voice", name: "Sofa" }],
  });
  privacy(false);
});
afterEach(() => {
  useVoice.setState({ ...IDLE_VOICE });
  useSpeakingStore.setState({ call: null, users: {} });
  resetVoiceRoster();
  useSession.setState({ user: null });
  queryClient.clear();
  setQueryScope(null, 0);
  vi.restoreAllMocks();
});

describe("the call view on a phone", () => {
  const button = () =>
    page.getByRole("button", { name: "Anrufansicht öffnen" });
  const view = () => page.getByRole("dialog", { name: "Sofa" });

  beforeEach(async () => {
    await page.viewport(390, 664);
    const real = window.matchMedia.bind(window);
    vi.spyOn(window, "matchMedia").mockImplementation((query) =>
      real(query.replaceAll("(pointer: coarse)", "(min-width: 0px)")),
    );
    const seat = { channelId: "c", muted: false, deafened: false };
    useVoiceRoster.setState({
      byServer: {
        s: {
          "u-self": seat,
          "u-bob": seat,
          "u-cem": { ...seat, muted: true },
        },
      } as never,
    });
  });
  afterEach(() => page.viewport(1280, 800));

  it("shows who is there and who speaks, and mutes and hangs up", async () => {
    join("s", "c", "Sofa");
    await bar();
    // Only a press opens it.
    await expect.element(button()).toBeVisible();
    expect(view().query()).toBeNull();
    await userEvent.click(button());

    await expect.element(view()).toBeVisible();
    await expect
      .element(view().getByText("Gerade spricht niemand."))
      .toBeVisible();
    await expect
      .element(view().getByRole("listitem").filter({ hasText: "Cem" }))
      .toContainElement(
        view().getByRole("img", { name: "Stumm" }).element() as HTMLElement,
      );
    // A muted microphone's level is not speech.
    useSpeakingStore.setState({
      call: "s/c",
      users: { "u-bob": true, "u-cem": true },
    });
    await expect.element(view().getByText("Gerade spricht: Bob")).toBeVisible();

    const mute = view().getByRole("button", { name: "Stummschalten" });
    await userEvent.click(mute);
    await expect.element(mute).toHaveAttribute("aria-pressed", "true");
    expect(useVoice.getState().muted).toBe(true);
    await userEvent.click(view().getByRole("button", { name: "Taubschalten" }));
    expect(useVoice.getState().deafened).toBe(true);

    await userEvent.click(view().getByRole("button", { name: "Verlassen" }));
    expect(useVoice.getState().status).toBe("idle");
    await expect.poll(() => view().query()).toBeNull();

    // The next call does not open it by itself, even while the bar is
    // still on its way out.
    join("s", "c", "Sofa");
    await expect.element(button()).toHaveAttribute("aria-expanded", "false");
    expect(view().query()).toBeNull();
  });

  it("offers the speaker only where the browser lets it be chosen", async () => {
    join("s", "c", "Sofa");
    const speaker = () =>
      view().getByRole("combobox", { name: "Lautsprecher" });
    const { unmount } = await bar();
    await userEvent.click(button());
    await expect.element(speaker()).toBeVisible();
    await unmount();

    const own = Object.getOwnPropertyDescriptor(
      HTMLMediaElement.prototype,
      "setSinkId",
    )!;
    Reflect.deleteProperty(HTMLMediaElement.prototype, "setSinkId");
    try {
      await bar();
      await userEvent.click(button());
      await expect.element(view()).toBeVisible();
      expect(speaker().query()).toBeNull();
    } finally {
      Object.defineProperty(HTMLMediaElement.prototype, "setSinkId", own);
    }
  });

  it("is not there on a computer", async () => {
    vi.restoreAllMocks();
    join("s", "c", "Sofa");
    await bar();
    await expect
      .element(page.getByRole("button", { name: "Verlassen" }))
      .toBeVisible();
    expect(button().query()).toBeNull();
  });
});

describe("the system's media controls", () => {
  function Metadata() {
    useCallMediaMetadata();
    return null;
  }
  const shell = () =>
    render(
      <QueryClientProvider client={queryClient}>
        <Metadata />
      </QueryClientProvider>,
    );
  const shown = () => {
    const metadata = navigator.mediaSession.metadata;
    return (
      metadata && {
        title: metadata.title,
        artist: metadata.artist,
        picture: metadata.artwork[0]?.src,
      }
    );
  };
  const appIcon = () => `${location.origin}/icons/icon-192.png`;
  let fetched: string[];

  beforeEach(() => {
    fetched = [];
    vi.spyOn(window, "fetch").mockImplementation((input) => {
      const url = String(input);
      if (!/^\/api\/(server-icons|avatars)\//.test(url))
        return Promise.reject(new TypeError("offline"));
      fetched.push(url);
      return Promise.resolve(
        new Response(url, { headers: { "Content-Type": "image/webp" } }),
      );
    });
  });
  const data = (url: string) => `data:image/webp;base64,${btoa(url)}`;

  it("show the voice channel with its server's name and picture until the call ends", async () => {
    await shell();
    expect(shown()).toBeNull();
    join("s", "c", "Sofa");
    await expect
      .poll(shown)
      .toEqual({ title: "Sofa", artist: "Spieleabend", picture: data(ICON) });
    useVoice.setState({ ...IDLE_VOICE });
    await expect.poll(shown).toBeNull();
  });

  it("show a direct message's person", async () => {
    queryClient.setQueryData(dmKeys.list(SELF, scopeGeneration()), [
      {
        id: "d",
        kind: "dm",
        created_at: "2026-01-01T00:00:00Z",
        peer: { id: "u-bob", name: "Bob", avatar_url: AVATAR },
      },
    ]);
    join("d", "d", "Bob");
    await shell();
    await expect
      .poll(shown)
      .toEqual({ title: "Bob", artist: "", picture: data(AVATAR) });
  });

  it("say only that a call runs while the notifications' content is hidden or that is not known", async () => {
    const hidden = {
      title: "Anruf in Gelabber",
      artist: "",
      picture: appIcon(),
    };
    queryClient.removeQueries({ queryKey: privacyKey(scope()) });
    join("s", "c", "Sofa");
    await shell();
    await expect.poll(shown).toEqual(hidden);
    privacy(true);
    await expect.poll(shown).toEqual(hidden);
    expect(fetched).toEqual([]);
    privacy(false);
    await expect.poll(() => shown()?.title).toBe("Sofa");
  });
});
