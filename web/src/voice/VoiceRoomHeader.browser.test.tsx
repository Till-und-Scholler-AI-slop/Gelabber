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
  useVoiceRoster: (select: (state: unknown) => unknown) =>
    select({
      byServer: {
        s1: { alice: { channelId: "sofa", muted: false, deafened: false } },
      },
      live: { s1: { sofa: { alice: { s: true } } } },
      watches: {},
      calls: {},
    }),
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
  // The view as nobody chose one: Fokus, as someone else is live.
  useStageChoices.setState({ call: null, view: null, pinned: null });
});

const focused = () =>
  document.activeElement?.getAttribute("aria-label") ??
  document.activeElement?.textContent;

describe("the stage's header in a call", () => {
  it("keeps the channel's name on a stage beside the chat", async () => {
    const screen = await stage(468);
    const name = screen.getByRole("heading", {
      name: "Gaming-Lounge",
    });
    await expect.element(name).toBeVisible();
    await expect.poll(() => fits(name.element() as HTMLElement)).toBe(true);
    // The view and Kino as one menu, its button named after the view
    // (GEL-512; Fokus, as someone else is live); no buttons of their own.
    expect(screen.container.querySelector('[role="radiogroup"]')).toBeNull();
    expect(
      screen.container.querySelector("header .voice-stage-label"),
    ).toBeNull();
    const menu = screen.getByRole("button", { name: "Ansicht: Fokus" });
    await expect.element(menu).toHaveTextContent("Fokus");
    await expect.element(menu).toHaveAttribute("aria-haspopup", "menu");
    const button = menu.element() as HTMLElement;
    expect(button.scrollWidth).toBeLessThanOrEqual(button.clientWidth + 2);
    // The facts under the header, as on a phone.
    const header = screen.container.querySelector("header")!;
    expect(header.querySelector(".voice-header-facts")).toBeNull();
    await expect.element(screen.getByText("2 im Kanal · 1 Live")).toBeVisible();
  });

  it("cuts the facts short before the channel's name", async () => {
    const screen = await stage(780);
    const name = screen.getByRole("heading", { name: "Gaming-Lounge" });
    const facts = screen.container.querySelector<HTMLElement>(
      "header .voice-header-facts",
    )!;
    await expect.poll(() => fits(facts)).toBe(false);
    expect(fits(name.element() as HTMLElement)).toBe(true);
  });

  it("chooses the view and Kino from the one menu beside the chat", async () => {
    const screen = await stage(468);
    await screen.getByRole("button", { name: "Ansicht: Fokus" }).click();
    const focus = screen.getByRole("menuitemradio", { name: "Fokus" });
    await expect.element(focus).toHaveAttribute("aria-checked", "true");
    await expect
      .element(screen.getByRole("menuitemradio", { name: "Raster" }))
      .toHaveAttribute("aria-checked", "false");
    await screen.getByRole("menuitemradio", { name: "Raster" }).click();
    // Chosen, the menu closes and its button names the new view.
    await expect
      .element(screen.getByRole("button", { name: "Ansicht: Raster" }))
      .toBeVisible();
    await expect.poll(() => document.querySelector('[role="menu"]')).toBeNull();

    await screen.getByRole("button", { name: "Ansicht: Raster" }).click();
    await screen.getByRole("menuitem", { name: "Kino" }).click();
    await expect.poll(() => document.documentElement.dataset.kino).toBe("");
    // Its way out, then the focus back on the menu's button.
    await screen.getByRole("button", { name: /Kino verlassen/ }).click();
    await expect
      .poll(() => document.activeElement?.getAttribute("aria-label"))
      .toBe("Ansicht: Raster");
  });

  it("walks the menu by keys and gives the focus back to its button", async () => {
    const screen = await stage(468);
    await screen.getByRole("button", { name: "Ansicht: Fokus" }).click();
    const item = (name: string) =>
      screen.getByRole(name === "Kino" ? "menuitem" : "menuitemradio", {
        name,
      });
    (item("Raster").element() as HTMLElement).focus();
    await userEvent.keyboard("{ArrowDown}");
    expect(focused()).toBe("Fokus");
    await userEvent.keyboard("{ArrowDown}");
    expect(focused()).toBe("KinoK");
    // Then the stage in full screen and what it leaves out (GEL-180).
    await userEvent.keyboard("{End}");
    expect(focused()).toBe("Nur Personen mit Bild");
    await userEvent.keyboard("{ArrowDown}");
    expect(focused()).toBe("Raster");
    await userEvent.keyboard("{ArrowUp}");
    expect(focused()).toBe("Nur Personen mit Bild");
    await userEvent.keyboard("{Home}");
    expect(focused()).toBe("Raster");
    await userEvent.keyboard("{Escape}");
    await expect.poll(() => document.querySelector('[role="menu"]')).toBeNull();
    await expect.poll(focused).toBe("Ansicht: Fokus");
  });

  it("closes the menu when K starts Kino, and Esc leaves it at once", async () => {
    const screen = await stage(468);
    await screen.getByRole("button", { name: "Ansicht: Fokus" }).click();
    (
      screen
        .getByRole("menuitemradio", { name: "Raster" })
        .element() as HTMLElement
    ).focus();
    await userEvent.keyboard("k");
    await expect.poll(() => document.documentElement.dataset.kino).toBe("");
    await expect.poll(() => document.querySelector('[role="menu"]')).toBeNull();
    await userEvent.keyboard("{Escape}");
    await expect
      .poll(() => document.documentElement.dataset.kino)
      .toBeUndefined();
    await expect.poll(focused).toBe("Ansicht: Fokus");
  });

  it("gives the focus back to the Kino button where the stage has room", async () => {
    const screen = await stage(900);
    await screen.getByRole("button", { name: "Kino" }).click();
    await expect.poll(() => document.documentElement.dataset.kino).toBe("");
    await screen.getByRole("button", { name: /Kino verlassen/ }).click();
    await expect
      .poll(() => document.documentElement.dataset.kino)
      .toBeUndefined();
    await expect.poll(focused).toBe("Kino");
  });

  it("names the view and Kino in words where the stage has room", async () => {
    const screen = await stage(900);
    const grid = screen.getByRole("radio", { name: "Raster" });
    await expect.element(grid).toHaveTextContent("Raster");
    expect(
      (grid.element().querySelector(".voice-stage-label") as HTMLElement)
        .offsetWidth,
    ).toBeGreaterThan(1);
    await expect.element(grid).not.toHaveAttribute("title");
    await expect
      .element(screen.getByRole("button", { name: "Kino" }))
      .toBeVisible();
    expect(screen.container.querySelector(".voice-stage-view-menu")).toBeNull();
    const header = screen.container.querySelector("header")!;
    await expect
      .element(page.elementLocator(header).getByText("2 im Kanal · 1 Live"))
      .toBeVisible();
  });
});
