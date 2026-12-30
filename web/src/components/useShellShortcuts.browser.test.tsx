// The shell's keys of GEL-210 on a page with the real router: where they
// lead, and when they do nothing.
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../servers/queries.ts", async (original) => ({
  ...(await original<typeof import("../servers/queries.ts")>()),
  useServers: () => ({ data: [] }),
  useServer: () => ({ data: undefined }),
}));
vi.mock("../dms/queries.ts", async (original) => ({
  ...(await original<typeof import("../dms/queries.ts")>()),
  useDms: () => ({ data: [] }),
}));
vi.mock("../forums/queries.ts", async (original) => ({
  ...(await original<typeof import("../forums/queries.ts")>()),
  useListedChannelId: (_server: unknown, id: string | undefined) => id,
}));
vi.mock("../messages/useBadge.ts", () => ({ useBadges: () => new Map() }));
vi.mock("../messages/notificationSettings.ts", async (original) => ({
  ...(await original<typeof import("../messages/notificationSettings.ts")>()),
  useNotificationSettings: () => ({ data: undefined }),
  useMutedChannels: () => [],
}));
vi.mock("../feedback/queries.ts", () => ({
  useFeedbackStatus: () => ({ data: undefined }),
}));

import { useSession } from "../auth/store.ts";
import {
  rememberSettingsArea,
  useLastSettingsArea,
} from "../pages/lastSettingsArea.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import { registerComposer } from "./composerFocus.ts";
import { typed } from "./shortcutSheet.testing.ts";
import { useSidePanel } from "./sidePanel.ts";
import { useShellShortcuts } from "./useShellShortcuts.ts";

function Workspace() {
  const [shown, setShown] = useState(true);
  useSidePanel(() => setShown((was) => !was));
  useShellShortcuts({
    serverId: undefined,
    channelId: undefined,
    dms: false,
    onSwitcher: () => {},
    onInbox: () => {},
    onHelp: () => {},
  });
  return (
    <>
      <button type="button" className="member-panel-toggle">
        Umschalten
      </button>
      <aside className="member-panel-drawer" hidden={!shown}>
        <button type="button">Ada</button>
      </aside>
      <dialog aria-label="Frage">
        <button type="button">Ja</button>
      </dialog>
    </>
  );
}

async function workspace() {
  const router = createRouter({
    routeTree: createRootRoute({
      component: Workspace,
      notFoundComponent: () => null,
    }),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await render(<RouterProvider router={router as never} />);
  await expect
    .element(page.getByRole("button", { name: "Umschalten" }))
    .toBeVisible();
  return { path: () => router.state.location.pathname };
}

const joined = { status: "joined", serverId: "s1", channelId: "c9" } as const;
const USER = "u1";

beforeEach(() => {
  useSession.setState({ user: { id: USER } as never });
  // It is kept in the storage, which test files share.
  useLastSettingsArea.setState({ byUser: {} });
});
afterEach(() => {
  useVoice.setState({ ...IDLE_VOICE }, true);
  document.documentElement.removeAttribute("data-kino");
});

describe("the shell's keys", () => {
  it("Strg+, opens Appearance first, then the last area, in a call sound and video", async () => {
    const { path } = await workspace();
    await userEvent.keyboard(typed("settings"));
    await expect.poll(path).toBe("/settings/appearance");
    rememberSettingsArea(USER, "security");
    // Another account's last area is its own.
    rememberSettingsArea("u2", "privacy");
    await userEvent.keyboard(typed("settings"));
    await expect.poll(path).toBe("/settings/security");
    useVoice.setState(joined);
    await userEvent.keyboard(typed("settings"));
    await expect.poll(path).toBe("/settings/media");
  });

  it("Strg+Alt+V opens the call's voice channel, and nothing without a call", async () => {
    const { path } = await workspace();
    await userEvent.keyboard(typed("callChannel"));
    expect(path()).toBe("/");
    useVoice.setState(joined);
    await userEvent.keyboard(typed("callChannel"));
    await expect.poll(path).toBe("/s/s1/c/c9");
    // A conversation's call leads to the conversation (GEL-322).
    useVoice.setState({ status: "joined", serverId: "d1", channelId: "d1" });
    await userEvent.keyboard(typed("callChannel"));
    await expect.poll(path).toBe("/d/d1");
  });

  it("Strg+Alt+Y hides and shows the panel, whose focus goes to its button", async () => {
    await workspace();
    const member = page.getByRole("button", { name: "Ada" });
    (member.element() as HTMLElement).focus();
    await userEvent.keyboard(typed("memberList"));
    await expect.element(member).not.toBeInTheDocument();
    await expect
      .element(page.getByRole("button", { name: "Umschalten" }))
      .toHaveFocus();
    await userEvent.keyboard(typed("memberList"));
    await expect.element(member).toBeVisible();
    // Kino covers the panel.
    document.documentElement.setAttribute("data-kino", "");
    await userEvent.keyboard(typed("memberList"));
    await expect.element(member).toBeVisible();
  });

  it("hands the composer its tools, and nothing while a dialog is open", async () => {
    const { path } = await workspace();
    const open = vi.fn();
    const undo = registerComposer(document.createElement("textarea"), open);
    const all = ["emoji", "gif", "attach"] as const;
    for (const id of all) await userEvent.keyboard(typed(id));
    expect(open.mock.calls).toEqual([["emoji"], ["gif"], ["attach"]]);

    useVoice.setState(joined);
    document.querySelector("dialog")!.showModal();
    for (const id of [...all, "settings", "callChannel", "memberList"] as const)
      await userEvent.keyboard(typed(id));
    expect(open).toHaveBeenCalledTimes(3);
    expect(path()).toBe("/");
    expect(document.querySelector("aside")!.hidden).toBe(false);
    undo();
  });
});
