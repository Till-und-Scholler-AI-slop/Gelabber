import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const navigate = vi.hoisted(() => vi.fn(() => Promise.resolve()));
const shown = vi.hoisted(() => ({ channelId: "plaudern" }));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => navigate,
  useParams: () => shown,
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
}));
const joinVoice = vi.hoisted(() => vi.fn());
vi.mock("./session.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./session.ts")>()),
  joinVoice,
}));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { ParticipantRowView } from "../components/ChannelSidebar.tsx";
import { MemberProfileDialog } from "../components/MemberProfileDialog.tsx";
import { clearToasts } from "../components/toasts.ts";
import "../index.css";
import { queryClient, setQueryScope } from "../queryClient.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Permission, ServerDetail } from "../servers/types.ts";
import { LiveHint } from "./LiveHint.tsx";
import { useVoiceRoster } from "./roster.ts";
import { IDLE_VOICE, useVoice } from "./voiceStore.ts";

const member = (user_id: string, name: string) => ({
  user_id,
  name,
  username: user_id,
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at: "2026-09-13T00:00:00Z",
  deactivated: false,
  bot: false,
  role: "member",
  role_ids: [],
});
const server = (permissions: Permission[] = ["join_voice"]) =>
  ({
    id: "s1",
    name: "Spieleabend",
    role: "member",
    permissions,
    member_permissions: [],
    categories: [],
    roles: [],
    emoji: [],
    welcome: null,
    directory_join_mode: null,
    channel_notices: [],
    forums: true,
    rules: null,
    members: [member("lena", "Lena"), member("jonas", "Jonas")],
    channels: [
      { id: "sofa", name: "Sofa", kind: "voice" },
      { id: "garten", name: "Garten", kind: "voice" },
    ],
  }) as unknown as ServerDetail;

const inSofa = { muted: false, deafened: false, channelId: "sofa" };
const live = (...people: string[]) =>
  useVoiceRoster.setState({
    byServer: { s1: Object.fromEntries(people.map((id) => [id, inSofa])) },
    live: {
      s1: { sofa: Object.fromEntries(people.map((id) => [id, { s: true }])) },
    },
  });
const callIn = (channelId: string) =>
  useVoice.setState({
    ...IDLE_VOICE,
    status: "joined",
    serverId: "s1",
    channelId,
  });
const openedSofa = () =>
  expect(navigate).toHaveBeenCalledExactlyOnceWith({
    to: "/s/$serverId/c/$channelId",
    params: { serverId: "s1", channelId: "sofa" },
  });
const joinedToWatchJonas = () =>
  expect(joinVoice).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({
      serverId: "s1",
      channelId: "sofa",
      channelName: "Sofa",
      watch: ["jonas"],
      muted: true,
    }),
  );
const wrap = (node: ReactNode) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      {node}
    </QueryClientProvider>,
  );
const watch = () => page.getByRole("button", { name: "Zuschauen" });

beforeEach(() => {
  useSession.setState({
    user: { id: "lena", name: "Lena" } as never,
  });
  // A join looks in the app's own cache for what stands before the call.
  setQueryScope("lena", scopeGeneration());
  queryClient.setQueryData(
    serverKeys.detail("lena", scopeGeneration(), "s1"),
    server(["join_voice"]),
  );
  live("jonas");
});
afterEach(() => {
  queryClient.clear();
  setQueryScope(null, scopeGeneration());
  navigate.mockClear();
  joinVoice.mockClear();
  clearToasts();
  useSession.setState({ user: null });
  useVoice.setState({ ...IDLE_VOICE });
  useVoiceRoster.setState({ byServer: {}, live: {} });
});

describe("someone live in the channel list (GEL-234)", () => {
  const onOpenProfile = vi.fn();
  beforeEach(() => onOpenProfile.mockClear());
  const row = ({
    userId = "jonas",
    name = "Jonas",
    permissions = ["join_voice"] as Permission[],
    isLive = true,
    coarse = false,
  } = {}) =>
    wrap(
      <ParticipantRowView
        row={{
          kind: "participant",
          key: `p-${userId}`,
          member: {
            user_id: userId,
            name,
            avatar_url: null,
            server_avatar_url: null,
          },
          flags: inSofa,
          live: isLive,
        }}
        server={server(permissions)}
        coarse={coarse}
        onOpenProfile={onOpenProfile}
      />,
    );
  const person = () => page.getByRole("button", { name: /^(Jonas|Lena)/ });

  it("is watched from the button that shows on hover; a click on the name opens the profile", async () => {
    await row();
    expect(watch().query()).toBeNull();
    await userEvent.hover(person());
    await userEvent.click(watch());
    openedSofa();
    joinedToWatchJonas();
    expect(onOpenProfile).not.toHaveBeenCalled();
    await userEvent.click(person());
    expect(onOpenProfile).toHaveBeenCalledExactlyOnceWith("jonas");
  });

  it("is watched from the keyboard, and from the row's menu", async () => {
    await row();
    await userEvent.keyboard("{Tab}");
    await expect.element(person()).toHaveFocus();
    await userEvent.keyboard("{ArrowRight}");
    await expect.element(watch()).toHaveFocus();

    await userEvent.click(person(), { button: "right" });
    const menu = page.getByRole("menu", { name: "Jonas" });
    await expect.element(menu).toBeVisible();
    expect(onOpenProfile).not.toHaveBeenCalled();
    await userEvent.click(
      menu.getByRole("menuitem", { name: "Profil", exact: true }),
    );
    expect(onOpenProfile).toHaveBeenCalledExactlyOnceWith("jonas");
    await userEvent.click(person(), { button: "right" });
    await userEvent.click(menu.getByRole("menuitem", { name: "Zuschauen" }));
    openedSofa();
    joinedToWatchJonas();
  });

  it("has Zuschauen only in the menu on a touch screen", async () => {
    await row({ coarse: true });
    await userEvent.hover(person());
    expect(watch().query()).toBeNull();
    await userEvent.click(person(), { button: "right" });
    await expect
      .element(page.getByRole("menuitem", { name: "Zuschauen" }))
      .toBeVisible();
  });

  it("says Zum Kanal during another call and only opens the page", async () => {
    callIn("garten");
    await row();
    await userEvent.hover(person());
    await userEvent.click(page.getByRole("button", { name: "Zum Kanal" }));
    openedSofa();
    expect(joinVoice).not.toHaveBeenCalled();
  });

  it.each([
    ["without the right to join", { permissions: [] }],
    ["for oneself", { userId: "lena", name: "Lena" }],
    ["for someone who is not live", { isLive: false }],
  ])("offers nothing to watch %s", async (_case, options) => {
    await row(options);
    await userEvent.hover(person());
    expect(watch().query()).toBeNull();
    await userEvent.click(person(), { button: "right" });
    expect(onOpenProfile).toHaveBeenCalledOnce();
    expect(page.getByRole("menu").query()).toBeNull();
  });
});

describe("someone live in their profile (GEL-234)", () => {
  const profile = (permissions?: Permission[]) => {
    const onClose = vi.fn();
    return wrap(
      <MemberProfileDialog
        server={server(permissions)}
        memberId="jonas"
        onClose={onClose}
      />,
    ).then(() => onClose);
  };

  it("says where, and joins to watch", async () => {
    const onClose = await profile();
    await expect.element(page.getByText("Live in Sofa")).toBeVisible();
    await userEvent.click(watch());
    expect(onClose).toHaveBeenCalledOnce();
    openedSofa();
    joinedToWatchJonas();
  });

  it("says only where without the right to join", async () => {
    await profile([]);
    await expect.element(page.getByText("Live in Sofa")).toBeVisible();
    expect(watch().query()).toBeNull();
  });

  it("says In Sofa with Beitreten for someone there and not live (GEL-241)", async () => {
    useVoiceRoster.setState({ live: {} });
    const onClose = await profile();
    await expect.element(page.getByText("In Sofa")).toBeVisible();
    expect(watch().query()).toBeNull();
    await userEvent.click(page.getByRole("button", { name: "Beitreten" }));
    expect(onClose).toHaveBeenCalledOnce();
    openedSofa();
    expect(joinVoice).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ serverId: "s1", channelId: "sofa" }),
    );
  });

  it.each([
    ["in the same call", () => callIn("sofa"), undefined],
    ["without the right to join", () => {}, [] as Permission[]],
  ])("offers no Beitreten %s", async (_case, before, permissions) => {
    useVoiceRoster.setState({ live: {} });
    before();
    await profile(permissions);
    await expect.element(page.getByText("In Sofa")).toBeVisible();
    expect(page.getByRole("button", { name: "Beitreten" }).query()).toBeNull();
  });
});

describe("the own Live in the header (GEL-234)", () => {
  const toOwn = () => page.getByRole("button", { name: "Zum Live" });

  it("leads from another page to the call", async () => {
    live("lena");
    callIn("sofa");
    await wrap(<LiveHint server={server()} variant="pill" />);
    await userEvent.click(toOwn());
    openedSofa();
    expect(joinVoice).not.toHaveBeenCalled();
  });

  it("is not offered on the call's own page, nor for someone else's Live", async () => {
    live("lena");
    callIn("sofa");
    shown.channelId = "sofa";
    try {
      const own = await wrap(<LiveHint server={server()} variant="pill" />);
      await expect
        .element(page.getByText("Live", { exact: true }))
        .toBeVisible();
      expect(toOwn().query()).toBeNull();
      await own.unmount();
    } finally {
      shown.channelId = "plaudern";
    }
    live("jonas");
    await wrap(<LiveHint server={server()} variant="pill" />);
    await expect.element(page.getByText("Live", { exact: true })).toBeVisible();
    expect(toOwn().query()).toBeNull();
  });
});
