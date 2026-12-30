// The quick switcher in the browser: an invite pasted into it (GEL-119),
// the way back to the last place and the prefixes (GEL-196), people and
// settings (GEL-200).

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const fixture = vi.hoisted(() => ({
  navigate: vi.fn(),
  dms: [] as DirectMessage[],
  members: [] as { user_id: string; name: string; username: string }[],
  openDm: vi.fn(),
}));
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => fixture.navigate,
}));
vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => "u1",
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServers: () => ({ data: [] }),
  useServerDetails: () => [
    { id: "s1", name: "Spieleabend", channels: [], members: fixture.members },
  ],
}));
vi.mock("../dms/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/queries.ts")>()),
  useDms: () => ({ data: fixture.dms }),
}));
vi.mock("../dms/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/api.ts")>()),
  openDm: fixture.openDm,
}));
vi.mock("../friends/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../friends/queries.ts")>()),
  useFriends: () => ({ data: undefined }),
}));
vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set(),
}));
vi.mock("../feedback/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../feedback/queries.ts")>()),
  useFeedbackStatus: () => ({ data: undefined }),
}));
vi.mock("../messages/useBadge.ts", () => ({ useBadges: () => new Map() }));
vi.mock("../messages/UnreadBadge.tsx", () => ({ UnreadBadge: () => null }));
vi.mock("../people/nicknames.ts", () => ({ useNicknames: () => new Map() }));
vi.mock("./confirmedActions.ts", () => ({
  useMarkEverythingRead: () => ({ unread: false, markRead: vi.fn() }),
}));

import "../index.css";
import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import type { DirectMessage } from "../dms/types.ts";
import { closeJoinDialog, useJoinDialog } from "../servers/joinDialog.ts";
import { useRecentPlaces } from "../servers/recentPlaces.ts";
import { QuickSwitcher } from "./QuickSwitcher.tsx";
import { useToasts } from "./toasts.ts";

const CODE = "k7xm2pqrstuv";
const open = vi.spyOn(window, "open").mockReturnValue(null);
const onClose = vi.fn();
beforeEach(() => {
  open.mockClear();
  onClose.mockReset();
  fixture.navigate.mockReset();
  closeJoinDialog();
  fixture.dms = [];
  fixture.members = [];
  fixture.openDm.mockReset();
  useToasts.setState({ toasts: [] });
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", email: "ada@example.com", name: "Ada" } as never,
  });
  useRecentPlaces.setState({ byUser: {} });
});

const show = (current?: string) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <QuickSwitcher open onClose={onClose} current={current} />
    </QueryClientProvider>,
  );

async function paste(text: string) {
  await show();
  await page.getByRole("combobox").fill(text);
}

it("joins with an invite of this instance on Enter", async () => {
  await paste(`${location.origin}/invite/${CODE}`);
  await expect
    .element(page.getByRole("option", { name: /^Einladung öffnen/ }))
    .toHaveAttribute("aria-selected", "true");
  expect(fixture.navigate).not.toHaveBeenCalled();
  await userEvent.keyboard("{Enter}");
  expect(useJoinDialog.getState()).toEqual({ open: true, code: CODE });
  expect(onClose).toHaveBeenCalledOnce();
});

it("opens an invite of another instance in a new tab once it is picked", async () => {
  await paste(`https://other.example/invite/${CODE}`);
  const option = page.getByRole("option", {
    name: /^other.example im Browser öffnen/,
  });
  await expect.element(option).toBeVisible();
  expect(open).not.toHaveBeenCalled();
  await option.click();
  expect(open).toHaveBeenCalledExactlyOnceWith(
    `https://other.example/invite/${CODE}`,
    "_blank",
    "noopener,noreferrer",
  );
  expect(fixture.navigate).not.toHaveBeenCalled();
});

const dm = (id: string, name: string): DirectMessage => ({
  id,
  kind: "dm",
  callable: true,
  created_at: "2026-09-13T00:00:00Z",
  peer: { id: `u-${id}`, name, avatar_url: null },
});

it("returns to the place before on Enter, for this account", async () => {
  fixture.dms = [dm("d1", "Jonas"), dm("d2", "Mia"), dm("d3", "Tom")];
  const { visit } = useRecentPlaces.getState();
  for (const id of ["d2", "d3", "d1"]) visit("u1", id);
  visit("u2", "d2");
  await show("d1");
  await expect
    .element(page.getByRole("option", { name: /Tom/, selected: true }))
    .toBeVisible();
  await userEvent.keyboard("{Enter}");
  expect(fixture.navigate).toHaveBeenCalledExactlyOnceWith({
    to: "/d/$channelId",
    params: { channelId: "d3" },
  });
});

it("keeps the search to one kind by a button or its sign", async () => {
  fixture.dms = [dm("d1", "Jonas")];
  await paste("jon");
  await page.getByRole("button", { name: "Nur Personen" }).click();
  await expect.element(page.getByRole("combobox")).toHaveValue("@jon");
  await expect.element(page.getByRole("combobox")).toHaveFocus();
  await expect
    .element(page.getByRole("option", { name: /Jonas/ }))
    .toBeVisible();
  // Another one takes its place, the same one again ends it.
  await page.getByRole("button", { name: "Nur Kanäle" }).click();
  await expect.element(page.getByRole("combobox")).toHaveValue("#jon");
  await page.getByRole("button", { name: "Nur Kanäle" }).click();
  await expect.element(page.getByRole("combobox")).toHaveValue("jon");
  await page.getByRole("combobox").fill("#");
  await expect
    .element(page.getByText("Nichts gefunden für „#“."))
    .toBeVisible();
});

it("opens a new conversation with a member of a shared server on Enter", async () => {
  fixture.members = [{ user_id: "u-mia", name: "Mia", username: "waldfee" }];
  const opened = Promise.withResolvers<DirectMessage>();
  fixture.openDm.mockReturnValue(opened.promise);
  await paste("waldf");
  await expect
    .element(page.getByRole("option", { name: /Mia.*Spieleabend/ }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => fixture.openDm.mock.calls).toEqual([["u-mia"]]);
  // Until the server answers the switcher stays.
  expect(onClose).not.toHaveBeenCalled();
  opened.resolve(dm("d9", "Mia"));
  await expect
    .poll(() => fixture.navigate.mock.calls)
    .toEqual([[{ to: "/d/$channelId", params: { channelId: "d9" } }]]);
  expect(onClose).toHaveBeenCalledOnce();
});

it("says why the server refuses a conversation and stays open", async () => {
  fixture.members = [{ user_id: "u-mia", name: "Mia", username: "mia" }];
  fixture.openDm.mockRejectedValue(new ApiError("forbidden", 403, "forbidden"));
  await paste("mia");
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => useToasts.getState().toasts.map((toast) => toast.message))
    .toEqual([expect.stringMatching(/^Unterhaltung nicht geöffnet\. ./)]);
  expect(onClose).not.toHaveBeenCalled();
  expect(fixture.navigate).not.toHaveBeenCalled();
});

it("opens the settings at the section on Enter", async () => {
  await paste("microphone");
  await expect
    .element(page.getByRole("option", { name: /^Mikrofon\b/ }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{Enter}");
  expect(fixture.navigate).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({
      to: "/settings/$area",
      params: { area: "media" },
      hash: "input",
    }),
  );
  expect(onClose).toHaveBeenCalledOnce();
});
