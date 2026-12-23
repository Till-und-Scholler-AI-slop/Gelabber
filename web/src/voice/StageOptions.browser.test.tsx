// What each person leaves out of the stage for themselves, and the stage in
// full screen (GEL-180), as they press it.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import "../components/chat.css";
import "./room.css";
import "./viewer.css";
import type { ServerDetail } from "../servers/types.ts";
import type { VoiceState } from "./session.ts";

const fixture = vi.hoisted(() => ({
  voice: {} as unknown as VoiceState,
  muted: vi.fn(),
}));
vi.mock("./session.ts", async (original) => ({
  ...(await original<typeof import("./session.ts")>()),
  useVoice: (select?: (state: VoiceState) => unknown) =>
    select ? select(fixture.voice) : fixture.voice,
  toggleMute: fixture.muted,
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
        s1: Object.fromEntries(
          ["mia", "ben", "kim"].map((id) => [
            id,
            { channelId: "sofa", muted: false, deafened: false },
          ]),
        ),
      },
      live: {},
      watches: {},
      calls: {},
    }),
}));
vi.mock("./VoiceTile.tsx", async (original) => ({
  ...(await original<typeof import("./VoiceTile.tsx")>()),
  VoiceTile: ({ label }: { label: string }) => (
    <div data-testid="picture">{label}</div>
  ),
}));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: ReactNode }) => <a>{children}</a>,
  useNavigate: () => () => Promise.resolve(),
}));

import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { useStageChoices } from "./stageView.ts";
import { resetUserVolumesForTests } from "./userVolume.ts";
import { keepVoicePlaces, useVoicePlaces } from "./voicePlaces.ts";
import { VoiceRoom } from "./VoiceRoom.tsx";

const server = {
  id: "s1",
  name: "Spieleabend",
  role: "member",
  permissions: ["join_voice"],
  members: [
    ["mia", "Mia"],
    ["ben", "Ben"],
    ["kim", "Kim"],
  ].map(([user_id, name]) => ({
    user_id,
    name,
    username: user_id,
    avatar_url: null,
    joined_at: "",
    deactivated: false,
    bot: false,
    role: "member",
    role_ids: [],
  })),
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

const ui = () => (
  <QueryClientProvider client={new QueryClient()}>
    <div
      className="lr-channel-content"
      style={{
        display: "flex",
        flexDirection: "column",
        width: 1000,
        height: 700,
      }}
    >
      <VoiceRoom server={server} channelId="sofa" channelName="Sofa" />
    </div>
  </QueryClientProvider>
);

const texts = (selector: string) =>
  [...document.querySelectorAll(selector)].map((each) => each.textContent);
/** The pictures on the stage, by the names on them. */
const pictures = () => texts('[data-testid="picture"]');
/** The people in the row "Ohne Kamera". */
const row = () => texts(".voice-stage-people .voice-room-profile-name");

const choose = async (name: string) => {
  if (!document.querySelector('[role="menu"]'))
    await page.getByRole("button", { name: "Bühne anpassen" }).click();
  await page.getByRole("menuitemcheckbox", { name }).click();
};

beforeEach(async () => {
  await page.viewport(1280, 800);
  useStageChoices.setState({ call: null, view: null, pinned: null });
  fixture.muted.mockClear();
  fixture.voice = {
    status: "joined",
    connection: "connected",
    mic: "live",
    lostCall: null,
    serverId: "s1",
    channelId: "sofa",
    channelName: "Sofa",
    muted: false,
    deafened: false,
    camera: true,
    sharing: false,
    sourceWatchSupported: true,
    sourceAudio: {},
    sourceSubscriptions: {},
    liveViewModes: {},
    localCamera: null,
    localScreen: null,
    remote: {},
    participants: { mia: { pubs: ["v"] }, ben: { pubs: ["v"] } },
    playbackBlocked: false,
  } as unknown as VoiceState;
});
afterEach(async () => {
  if (document.fullscreenElement) await document.exitFullscreen();
  resetMediaSettingsForTests();
  resetUserVolumesForTests();
  keepVoicePlaces([]);
});

describe("the stage as each person wants it", () => {
  it("hides one person's camera from their menu and shows it again", async () => {
    const screen = await render(ui());
    expect(pictures()).toEqual(["Mia", "Ben", "Rafi (du)"]);
    expect(row()).toEqual(["Kim"]);
    const options = screen.getByRole("button", { name: "Optionen für Mia" });
    await options.click();
    await screen.getByRole("button", { name: "Kamera ausblenden" }).click();

    await expect.poll(pictures).toEqual(["Ben", "Rafi (du)"]);
    expect(row()).toEqual(["Mia", "Kim"]);
    // In words, not only for a screen reader.
    const note = screen.getByText("Im Raum · Kamera ausgeblendet");
    await expect.element(note).toBeVisible();
    expect(
      (note.element() as HTMLElement).getBoundingClientRect().width,
    ).toBeGreaterThan(50);
    // Her camera still runs, for everyone else.
    await expect
      .element(screen.getByText("4 im Kanal · 3 Kameras"))
      .toBeVisible();

    await options.click();
    await screen.getByRole("button", { name: "Kamera einblenden" }).click();
    await expect.poll(pictures).toEqual(["Mia", "Ben", "Rafi (du)"]);
    // "Zurücksetzen" shows it again as well.
    await options.click();
    await screen.getByRole("button", { name: "Kamera ausblenden" }).click();
    await expect.poll(pictures).toEqual(["Ben", "Rafi (du)"]);
    await options.click();
    await screen.getByRole("button", { name: "Zurücksetzen" }).click();
    await expect.poll(pictures).toEqual(["Mia", "Ben", "Rafi (du)"]);
  });

  it("hides the own picture and keeps saying that the camera sends", async () => {
    const screen = await render(ui());
    await choose("Eigenes Bild ausblenden");
    // The switch keeps its size, so the label has the rest of the line.
    expect(
      document
        .querySelector(".voice-menu-switch-track")!
        .getBoundingClientRect().width,
    ).toBe(32);
    await expect.poll(pictures).toEqual(["Mia", "Ben"]);
    expect(row()).toEqual(["Kim"]);
    await expect
      .element(screen.getByText("Kamera an", { exact: true }))
      .toBeVisible();
    expect(useMediaSettings.getState().hideOwnPicture).toBe(true);

    // The last picture: the stage of people, the mark and the way back stay.
    fixture.voice.participants = {};
    await screen.rerender(ui());
    await expect.poll(pictures).toEqual([]);
    await expect
      .element(screen.getByText("Kamera an", { exact: true }))
      .toBeVisible();
    await choose("Eigenes Bild ausblenden");
    await expect.poll(pictures).toEqual(["Rafi (du)"]);
  });

  it("leaves out the people without a picture and says how many, but is never empty", async () => {
    const screen = await render(ui());
    await choose("Nur Personen mit Bild");
    await expect.poll(row).toEqual([]);
    await expect
      .element(screen.getByText("1 Person ohne Bild ausgeblendet"))
      .toBeVisible();
    // A hidden camera is no picture here.
    await userEvent.keyboard("{Escape}");
    await screen.getByRole("button", { name: "Optionen für Mia" }).click();
    await screen.getByRole("button", { name: "Kamera ausblenden" }).click();
    await expect
      .element(screen.getByText("2 Personen ohne Bild ausgeblendet"))
      .toBeVisible();
    expect(pictures()).toEqual(["Ben", "Rafi (du)"]);

    fixture.voice.participants = {};
    fixture.voice.camera = false;
    await screen.rerender(ui());
    await expect
      .poll(() => texts(".voice-room-profile-name"))
      .toEqual(["Mia", "Ben", "Kim", "Rafi (du)"]);
    expect(screen.container.textContent).not.toContain("ausgeblendet");
  });

  it("shows the whole stage in full screen, and Esc or its button leaves it", async () => {
    const screen = await render(ui());
    // From Fokus, where one picture is large: full screen shows the grid.
    await screen.getByRole("radio", { name: "Fokus" }).click();
    const room = screen.container.querySelector(".voice-room")!;
    const stage = () => room.querySelector<HTMLElement>(".voice-stage")!;
    expect(stage().dataset.view).toBe("fokus");
    const enter = async () => {
      await screen.getByRole("button", { name: "Bühne anpassen" }).click();
      await screen.getByRole("menuitem", { name: "Bühne im Vollbild" }).click();
      await expect.poll(() => document.fullscreenElement).toBe(room);
      await expect.poll(() => stage().dataset.view).toBe("raster");
    };
    await enter();
    expect(pictures()).toEqual(["Mia", "Ben", "Rafi (du)"]);
    // Kino's key is not the stage's here, the mute key is.
    await userEvent.keyboard("k");
    expect(document.documentElement.dataset.kino).toBeUndefined();
    await userEvent.keyboard("m");
    expect(fixture.muted).toHaveBeenCalledTimes(1);

    await screen.getByRole("button", { name: "Vollbild beenden" }).click();
    await expect.poll(() => document.fullscreenElement).toBeNull();
    await expect.poll(() => stage().dataset.view).toBe("fokus");
    await expect
      .poll(() => document.activeElement?.getAttribute("aria-label"))
      .toBe("Bühne anpassen");

    // The call's last picture ends it too.
    await enter();
    fixture.voice.participants = {};
    fixture.voice.camera = false;
    await screen.rerender(ui());
    await expect.poll(() => document.fullscreenElement).toBeNull();
  });

  it("offers no full screen where the browser has none for elements", async () => {
    const enabled = vi
      .spyOn(document, "fullscreenEnabled", "get")
      .mockReturnValue(false);
    const screen = await render(ui());
    await screen.getByRole("button", { name: "Bühne anpassen" }).click();
    await expect
      .element(
        screen.getByRole("menuitemcheckbox", { name: "Nur Personen mit Bild" }),
      )
      .toBeVisible();
    expect(
      screen.getByRole("menuitem", { name: "Bühne im Vollbild" }).query(),
    ).toBeNull();
    enabled.mockRestore();
  });

  // GEL-194. On the stage Mia beside Ben, and Kim in the row "Ohne Kamera".
  it("places each voice by its tile, and keeps the places while the page is closed", async () => {
    const pans = () => useVoicePlaces.getState().pans;
    useMediaSettings.getState().patch({ hideOwnPicture: true });
    const screen = await render(ui());
    await expect.poll(() => pans().mia).toBeLessThan(-0.1);
    expect(pans().ben).toBeCloseTo(-pans().mia!, 1);
    expect(Object.keys(pans())).toEqual(["mia", "ben"]);

    // Ben in front, and the others in the row under him, Kim too.
    useStageChoices.setState({
      call: "s1/sofa",
      view: "fokus",
      pinned: "ben-v",
    });
    await expect.poll(() => pans().kim).toBeGreaterThan(0.05);
    expect(pans().ben).toBeUndefined();
    expect(pans().mia).toBeCloseTo(-pans().kim!, 1);

    const last = pans();
    await screen.unmount();
    expect(pans()).toEqual(last);
  });
});
