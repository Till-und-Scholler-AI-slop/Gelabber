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
  useVoiceRoster: Object.assign(
    (select: (state: unknown) => unknown) =>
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
    { subscribe: () => () => {} },
  ),
}));
vi.mock("./VoiceTile.tsx", async (original) => ({
  ...(await original<typeof import("./VoiceTile.tsx")>()),
  VoiceTile: ({
    label,
    menu,
    onSelect,
  }: {
    label: string;
    menu?: ReactNode;
    onSelect?: () => void;
  }) => (
    <>
      <div data-testid="picture" onClick={onSelect}>
        {label}
      </div>
      {menu}
    </>
  ),
}));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: ReactNode }) => <a>{children}</a>,
  useNavigate: () => () => Promise.resolve(),
}));

import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { pinPicture, useStageChoices } from "./stageView.ts";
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
/** The people without a picture. */
const row = () => texts(".voice-person:not(.has-video) .voice-person-profile");

const choose = async (name: string) => {
  if (!document.querySelector('[role="menu"]'))
    await page.getByRole("button", { name: "Ansicht" }).click();
  await page.getByRole("menuitemcheckbox", { name }).click();
};

beforeEach(async () => {
  await page.viewport(1280, 800);
  useStageChoices.setState(useStageChoices.getInitialState(), true);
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
    expect(pictures()).toEqual(["Rafi (du)", "Mia", "Ben"]);
    expect(row()).toEqual(["Kim"]);
    const options = screen.getByRole("button", { name: "Optionen für Mia" });
    await options.click();
    await screen.getByRole("menuitem", { name: "Kamera ausblenden" }).click();

    await expect.poll(pictures).toEqual(["Rafi (du)", "Ben"]);
    expect(row()).toEqual(["Mia", "Kim"]);
    await expect
      .element(screen.getByRole("listitem").filter({ hasText: "Mia" }))
      .toMatchTextContent("Kamera ausgeblendet");

    await options.click();
    await screen.getByRole("menuitem", { name: "Kamera einblenden" }).click();
    await expect.poll(pictures).toEqual(["Rafi (du)", "Mia", "Ben"]);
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
    expect(row()).toEqual(["Rafi (du)", "Kim"]);
    await expect
      .element(screen.getByTitle("Nur du siehst dein Bild nicht."))
      .toBeVisible();
    expect(useMediaSettings.getState().hideOwnPicture).toBe(true);

    // The last picture: the stage of people, the mark and the way back stay.
    fixture.voice.participants = {};
    await screen.rerender(ui());
    await expect.poll(pictures).toEqual([]);
    await expect
      .element(screen.getByTitle("Nur du siehst dein Bild nicht."))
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
    await screen.getByRole("menuitem", { name: "Kamera ausblenden" }).click();
    await expect
      .element(screen.getByText("2 Personen ohne Bild ausgeblendet"))
      .toBeVisible();
    expect(pictures()).toEqual(["Rafi (du)", "Ben"]);

    fixture.voice.participants = {};
    fixture.voice.camera = false;
    await screen.rerender(ui());
    await expect.poll(row).toEqual(["Rafi (du)", "Mia", "Ben", "Kim"]);
    expect(screen.container.textContent).not.toContain("ausgeblendet");
  });

  it("fills the screen from the menu and with F, and its button leaves it", async () => {
    const screen = await render(ui());
    const room = screen.container.querySelector(".voice-room")!;
    const full = () => expect.poll(() => document.fullscreenElement);
    await screen.getByRole("button", { name: "Ansicht" }).click();
    await screen.getByRole("menuitem", { name: "Vollbild" }).click();
    await full().toBe(room);
    expect(pictures()).toEqual(["Rafi (du)", "Mia", "Ben"]);
    // It takes the keys from the closing menu once it knows it is full.
    await expect.poll(() => document.activeElement).toBe(room);
    await userEvent.keyboard("m");
    expect(fixture.muted).toHaveBeenCalledTimes(1);

    await screen.getByRole("button", { name: "Vollbild beenden" }).click();
    await full().toBeNull();
    await expect
      .poll(() => document.activeElement?.getAttribute("aria-label"))
      .toBe("Ansicht");

    await userEvent.keyboard("f");
    await full().toBe(room);
    // The end of the call ends it too.
    fixture.voice.status = "idle";
    await screen.rerender(ui());
    await full().toBeNull();
  });

  it("brings a picture to the front with a press, and lets it go in its menu", async () => {
    const screen = await render(ui());
    const widths = () =>
      ["Rafi (du)", "Mia", "Ben"].map(
        (name) =>
          screen
            .getByTestId("picture")
            .filter({ hasText: name })
            .element()
            .closest("li")!
            .getBoundingClientRect().width,
      );
    await expect.poll(() => new Set(widths()).size).toBe(1);
    await screen.getByTestId("picture").filter({ hasText: "Mia" }).click();
    await expect
      .poll(() => {
        const [me, mia, ben] = widths();
        return mia! > me! * 2 && mia! > ben! * 2;
      })
      .toBe(true);
    await screen.getByRole("button", { name: "Optionen für Mia" }).click();
    await screen.getByRole("menuitem", { name: "Abpinnen" }).click();
    await expect.poll(() => new Set(widths()).size).toBe(1);
  });

  it("leaves F to a text field", async () => {
    await render(
      <>
        <input aria-label="Nachricht" />
        {ui()}
      </>,
    );
    await userEvent.click(page.getByRole("textbox", { name: "Nachricht" }));
    await userEvent.keyboard("f");
    await expect
      .element(page.getByRole("textbox", { name: "Nachricht" }))
      .toHaveValue("f");
    expect(document.fullscreenElement).toBeNull();
  });

  it("offers no full screen where the browser has none for elements", async () => {
    const enabled = vi
      .spyOn(document, "fullscreenEnabled", "get")
      .mockReturnValue(false);
    const screen = await render(ui());
    await screen.getByRole("button", { name: "Ansicht" }).click();
    await expect
      .element(
        screen.getByRole("menuitemcheckbox", { name: "Nur Personen mit Bild" }),
      )
      .toBeVisible();
    expect(
      screen.getByRole("menuitem", { name: "Vollbild" }).query(),
    ).toBeNull();
    enabled.mockRestore();
  });

  // GEL-194. The own place leads, then Mia, Ben and Kim.
  it("places each voice by its place, and keeps the places while the page is closed", async () => {
    const pans = () => useVoicePlaces.getState().pans;
    const screen = await render(ui());
    // Two by two: Mia and Kim on the right, Ben on the left.
    await expect.poll(() => pans().mia).toBeGreaterThan(0.1);
    expect(pans().kim).toBeGreaterThan(0.1);
    expect(pans().ben).toBeLessThan(-0.1);

    // Ben in front, in the middle, and the others in the row under him.
    pinPicture("s1/sofa", "ben-v");
    await expect.poll(() => pans().ben).toBeUndefined();
    expect(pans().kim).toBeGreaterThan(0.05);

    const last = pans();
    await screen.unmount();
    expect(pans()).toEqual(last);
  });
});
