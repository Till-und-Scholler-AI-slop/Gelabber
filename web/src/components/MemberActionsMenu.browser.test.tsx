// The member row's "…" menu: "Nachrichten von {name}" (GEL-144) beside the
// timeout, kick and ban.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const navigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => navigate,
}));

import { useSession } from "../auth/session.ts";
import { peekSearchRequest } from "../messages/searchRequest.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import type {
  Channel,
  Member,
  Permission,
  ServerDetail,
} from "../servers/types.ts";
import { MemberActionsMenu } from "./MemberActions.tsx";

const created_at = "2026-01-01T00:00:00Z";
const member = (user_id: string, name: string): Member => ({
  user_id,
  name,
  username: user_id,
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at: created_at,
  deactivated: false,
  bot: false,
  role: user_id === "lena" ? "owner" : "member",
  role_ids: [],
});
const channel = (id: string, kind: Channel["kind"]): Channel => ({
  id,
  server_id: "s1",
  category_id: null,
  name: id,
  kind,
  created_at,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
});
const jonas = member("jonas", "Jonas");

const menu = (permissions: Permission[], channels: Channel[]) => {
  const server: Parameters<typeof MemberActionsMenu>[0]["server"] &
    Pick<ServerDetail, "id"> = {
    id: "s1",
    name: "Wohnzimmer",
    role: "member",
    permissions,
    owner_id: "lena",
    roles: [],
    members: [member("lena", "Lena"), member("max", "Max"), jonas],
    channels,
  };
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <MemberActionsMenu
        server={server}
        member={jonas}
        fallback={<p>kein Menü</p>}
      />
    </QueryClientProvider>,
  );
};
const CHANNELS = [
  channel("lounge", "voice"),
  channel("eins", "text"),
  channel("zwei", "text"),
];

const open = () => page.getByRole("button", { name: "Aktionen für Jonas" });
const entry = () => page.getByRole("button", { name: "Nachrichten von Jonas" });

beforeEach(() => {
  navigate.mockReset();
  useLastChannel.setState({ byUser: {} });
  useSession.setState({
    status: "authenticated",
    user: { id: "max", name: "Max", email: "max@example.test" } as never,
  });
});
afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
});

it("opens the server's search for the member in the channel last open", async () => {
  useLastChannel.getState().remember("max", "s1", "zwei");
  await menu(["manage_messages"], CHANNELS);
  await open().click();
  await expect
    .element(page.getByRole("button", { name: "Sperren" }))
    .not.toBeInTheDocument();
  await entry().click();
  expect(navigate).toHaveBeenCalledExactlyOnceWith({
    to: "/s/$serverId/c/$channelId",
    params: { serverId: "s1", channelId: "zwei" },
    hash: undefined,
  });
  expect(peekSearchRequest("zwei")).toBe("from:jonas ");
  await expect.element(entry()).not.toBeInTheDocument();
});

it("opens the first text channel where none was open yet", async () => {
  await menu(["moderate_members"], CHANNELS);
  await open().click();
  await entry().click();
  expect(peekSearchRequest("eins")).toBe("from:jonas ");
});

it("is not there without the right or a channel to search", async () => {
  const none = page.getByText("kein Menü");
  const { unmount } = await menu(["manage_server"], CHANNELS);
  await expect.element(none).toBeVisible();
  await unmount();

  await menu(["manage_messages"], []);
  await expect.element(none).toBeVisible();
});
