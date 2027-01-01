// The stage's header in a call with pictures, measured in a browser: beside
// the chat the stage can be as narrow as a phone's in a wide window
// (GEL-211, design review F16).

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import "../components/chat.css";
import "./room.css";
import type { ServerDetail } from "../servers/types.ts";
import type { VoiceState } from "./session.ts";

const stream = vi.hoisted(() => ({ id: "source-from-alice" }) as MediaStream);
const fixture = vi.hoisted(() => ({
  voice: {
    status: "joined",
    connection: "connected",
    mic: "live",
    lostCall: null,
    serverId: "s1",
    channelId: "sofa",
    channelName: "Sofa",
    muted: false,
    deafened: false,
    camera: false,
    sharing: false,
    sourceWatchSupported: true,
    sourceAudio: {},
    sourceSubscriptions: {},
    liveViewModes: {},
    localCamera: null,
    localScreen: null,
    remote: { alice: { s: stream } },
    participants: { alice: { pubs: ["s"] } },
    playbackBlocked: false,
  } as unknown as VoiceState,
}));
vi.mock("./session.ts", async (original) => ({
  ...(await original<typeof import("./session.ts")>()),
  useVoice: (select?: (state: VoiceState) => unknown) =>
    select ? select(fixture.voice) : fixture.voice,
}));
const signedIn = vi.hoisted(() => ({
  useSession: (select: (state: unknown) => unknown) =>
    select({ user: { id: "self", name: "Rafi", avatar_url: null } }),
}));
vi.mock("../auth/session.ts", () => signedIn);
vi.mock("../auth/store.ts", () => signedIn);
vi.mock("./roster.ts", async (original) => ({
  ...(await original<typeof import("./roster.ts")>()),
  useVoiceRoster: Object.assign(
    (select: (state: unknown) => unknown) =>
      select({
        byServer: {
          s1: { alice: { channelId: "sofa", muted: false, deafened: false } },
        },
        live: { s1: { sofa: { alice: { s: true } } } },
        watches: {},
        calls: {},
      }),
    { subscribe: () => () => {} },
  ),
}));
vi.mock("./VoiceTile.tsx", () => ({
  VoiceTile: ({ label }: { label: string }) => <span>{label}</span>,
}));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: ReactNode }) => <a>{children}</a>,
  useNavigate: () => () => Promise.resolve(),
}));

import { ChatLinesIcon, SpeakerIcon, UsersIcon } from "../components/Icons.tsx";
import { useStageChoices } from "./stageView.ts";
import { VoiceRoom } from "./VoiceRoom.tsx";

const server = {
  id: "s1",
  name: "Spieleabend",
  role: "member",
  permissions: ["join_voice"],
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
} as unknown as ServerDetail;

/** The stage `width` wide, as the chat beside it leaves it. */
const stage = (width: number) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <div
        className="lr-channel-content"
        style={{ display: "flex", flexDirection: "column", width, height: 600 }}
      >
        <VoiceRoom
          server={server}
          channelId="sofa"
          channelName="Gaming-Lounge"
          // As ChannelPage.tsx: the server over the channel's name.
          title={
            <div className="lr-channel-title">
              <span className="lr-channel-title-server">Spieleabend</span>
              <span className="lr-channel-title-name">
                <SpeakerIcon size={18} />
                <h1>Gaming-Lounge</h1>
              </span>
            </div>
          }
          // The chat's and the member list's buttons.
          actions={
            <>
              <button type="button" className="lr-header-icon">
                <ChatLinesIcon size={18} />
              </button>
              <button type="button" className="lr-header-icon">
                <UsersIcon size={18} />
              </button>
            </>
          }
        />
      </div>
    </QueryClientProvider>,
  );

const fits = (element: HTMLElement) =>
  element.clientWidth > 0 && element.scrollWidth <= element.clientWidth;

beforeEach(async () => {
  await page.viewport(1280, 800);
  useStageChoices.setState(useStageChoices.getInitialState(), true);
});

const focused = () =>
  document.activeElement?.getAttribute("aria-label") ??
  document.activeElement?.textContent;

describe("the stage's header in a call", () => {
  it("keeps the channel's name on a stage beside the chat", async () => {
    const screen = await stage(468);
    const name = screen.getByRole("heading", { name: "Gaming-Lounge" });
    await expect.element(name).toBeVisible();
    await expect.poll(() => fits(name.element() as HTMLElement)).toBe(true);
    const header = screen.container.querySelector("header")!;
    expect(header.scrollWidth).toBeLessThanOrEqual(header.clientWidth);
    await expect
      .element(screen.getByRole("button", { name: "Ansicht" }))
      .toBeVisible();
  });

  it("makes everything the same size from its one menu, and takes it back", async () => {
    const screen = await stage(900);
    const live = () =>
      screen
        .getByText("Live von Mitglied")
        .element()
        .closest("li")!
        .getBoundingClientRect().width;
    await expect.poll(live).toBeGreaterThan(500);
    const front = live();
    const even = async () => {
      await screen.getByRole("button", { name: "Ansicht" }).click();
      return screen.getByRole("menuitemcheckbox", { name: "Alle gleich groß" });
    };
    await expect.element(await even()).toHaveAttribute("aria-checked", "false");
    await screen
      .getByRole("menuitemcheckbox", { name: "Alle gleich groß" })
      .click();
    // Chosen, the menu closes.
    await expect.poll(() => document.querySelector('[role="menu"]')).toBeNull();
    await expect.poll(live).toBeLessThan(front);
    const chosen = await even();
    await expect.element(chosen).toHaveAttribute("aria-checked", "true");
    await chosen.click();
    await expect.poll(live).toBe(front);
  });

  it("walks the menu by keys and gives the focus back to its button", async () => {
    const screen = await stage(468);
    await screen.getByRole("button", { name: "Ansicht" }).click();
    (
      screen
        .getByRole("menuitem", { name: "Vollbild" })
        .element() as HTMLElement
    ).focus();
    await userEvent.keyboard("{ArrowDown}");
    expect(focused()).toBe("Alle gleich groß");
    // What the stage leaves out comes last (GEL-180).
    await userEvent.keyboard("{End}");
    expect(focused()).toBe("Nur Personen mit Bild");
    await userEvent.keyboard("{ArrowDown}");
    expect(focused()).toBe("Vollbild");
    await userEvent.keyboard("{ArrowUp}");
    expect(focused()).toBe("Nur Personen mit Bild");
    await userEvent.keyboard("{Home}");
    expect(focused()).toBe("Vollbild");
    await userEvent.keyboard("{Escape}");
    await expect.poll(() => document.querySelector('[role="menu"]')).toBeNull();
    await expect.poll(focused).toBe("Ansicht");
  });
});
