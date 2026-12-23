// The room view (GEL-205) as people use it: picked in the header, a press or
// a key on a free seat, and what stays when pictures come and go.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import "../components/chat.css";
import "./room.css";
import "./viewer.css";
import { useInterfacePreferences } from "../interface/preferences.ts";
import type { ServerDetail } from "../servers/types.ts";

const signedIn = vi.hoisted(() => ({
  useSession: (select: (state: unknown) => unknown) =>
    select({ user: { id: "self", name: "Rafi", avatar_url: null } }),
}));
vi.mock("../auth/session.ts", () => signedIn);
vi.mock("../auth/store.ts", () => signedIn);
const gateway = vi.hoisted(() => ({ status: "open", send: vi.fn() }));
vi.mock("../ws/client.ts", async (original) => ({
  ...(await original<typeof import("../ws/client.ts")>()),
  getGateway: () => gateway,
}));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: ReactNode }) => <a>{children}</a>,
  useNavigate: () => () => Promise.resolve(),
}));

import { applyVoiceSig, resetVoiceRoster } from "./roster.ts";
import { useSpeakingStore } from "./speaking.ts";
import { useVoicePlaces } from "./voicePlaces.ts";
import { useVoice } from "./voiceStore.ts";
import { VoiceRoom } from "./VoiceRoom.tsx";

const PEOPLE = [
  ["self", "Rafi"],
  ["mia", "Mia"],
  ["ben", "Ben"],
] as const;
const server = {
  id: "s1",
  name: "Spieleabend",
  role: "member",
  permissions: ["join_voice"],
  members: PEOPLE.map(([user_id, name]) => ({
    user_id,
    name,
    username: user_id,
    avatar_url: null,
    joined_at: "",
    deactivated: false,
    bot: false,
    role: "member",
    role_ids: [],
    avatar_decoration: user_id === "mia" ? "ring" : null,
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

const queries = new QueryClient();
const sofa = (width: number, height = 700) => (
  <QueryClientProvider client={queries}>
    <div
      className="lr-channel-content"
      style={{ display: "flex", flexDirection: "column", width, height }}
    >
      <VoiceRoom server={server} channelId="sofa" channelName="Sofa" />
    </div>
  </QueryClientProvider>
);
const show = (width: number, height?: number) => render(sofa(width, height));

/** The gateway: `people` sit in the channel, each on their seat. */
const snapshot = (people: Record<string, number | undefined>) =>
  applyVoiceSig({
    op: "sig",
    t: "r",
    s: "s1",
    snap: Object.entries(people).map(([u, seat]) => ({ u, c: "sofa", seat })),
    calls: [],
  });
const moves = (u: string, seat: number) =>
  applyVoiceSig({ op: "sig", t: "seat", s: "s1", c: "sofa", u, seat });

const room = () => page.getByRole("list", { name: "Plätze im Raum" });
/** Who or what is on each seat, in the order a screen reader meets them. */
const onSeats = () =>
  [...room().element().children].map(
    (seat) =>
      seat.querySelector(".voice-room-profile-name")?.firstChild?.textContent ??
      seat.textContent,
  );
const free = (...seats: number[]) => seats.map((n) => `Platz ${n} nehmen`);

beforeEach(async () => {
  await page.viewport(1280, 800);
  gateway.send.mockClear();
  useVoice.setState({
    status: "joined",
    serverId: "s1",
    channelId: "sofa",
    channelName: "Sofa",
  });
  snapshot({ self: 0, mia: 1, ben: 2 });
});
afterEach(() => {
  resetVoiceRoster();
  useInterfacePreferences.setState(useInterfacePreferences.getInitialState());
  useSpeakingStore.setState(useSpeakingStore.getInitialState());
  useVoice.setState(useVoice.getInitialState());
});

describe("the room view", () => {
  it("seats everyone clockwise around the table once it is picked", async () => {
    await show(1000);
    await expect
      .element(page.getByRole("radio", { name: "Raster" }))
      .toBeChecked();
    await page.getByRole("radio", { name: "Raum" }).click();
    expect(onSeats()).toEqual([
      "Rafi",
      "Mia",
      "Ben",
      ...free(4, 5, 6, 7, 8, 9, 10, 11, 12),
    ]);
    const at = (n: number) =>
      room().element().children[n]!.getBoundingClientRect();
    expect(at(0).left).toBeLessThan(at(1).left);
    expect(at(6).top).toBeGreaterThan(at(0).bottom);
    expect(at(9).right).toBeLessThan(at(11).left);
  });

  it("plays each voice from its seat, and from the centre in the list (GEL-194)", async () => {
    const pans = () => useVoicePlaces.getState().pans;
    const { rerender } = await show(1000);
    await page.getByRole("radio", { name: "Raum" }).click();
    await expect.poll(() => pans().mia).toBeGreaterThan(0);
    expect(pans().ben).toBeGreaterThan(pans().mia!);
    // The seat at the left end of the table.
    moves("mia", 9);
    await expect.poll(() => pans().mia).toBeLessThan(-0.4);
    expect(pans().ben).toBeGreaterThan(0);
    await rerender(sofa(560));
    await expect.poll(pans).toEqual({});
  });

  it("draws an avatar's frame, until the speaking ring takes its place (GEL-335)", async () => {
    await show(1000);
    await page.getByRole("radio", { name: "Raum" }).click();
    const avatar = (name: string) =>
      page
        .getByRole("button", { name: `Profil von ${name}`, exact: true })
        .first()
        .element()
        .querySelector(".gel-avatar")!;
    const mia = avatar("Mia");
    expect(mia.closest(".gel-deco-ring")).not.toBeNull();
    const { width } = mia.getBoundingClientRect();
    expect(width).toBe(avatar("Ben").getBoundingClientRect().width);
    useSpeakingStore.setState({ call: "s1/sofa", users: { mia: true } });
    await expect.poll(() => mia.closest(".gel-deco-ring")).toBeNull();
    // The same picture, so it does not load again.
    expect(avatar("Mia")).toBe(mia);
    expect(mia.classList).toContain("is-speaking");
    expect(mia.getBoundingClientRect().width).toBe(width);
  });

  it("shows who speaks and who is muted, and opens a person's menu", async () => {
    await show(1000);
    await page.getByRole("radio", { name: "Raum" }).click();
    useSpeakingStore.setState({
      call: "s1/sofa",
      users: { mia: true },
    });
    applyVoiceSig({
      op: "sig",
      t: "m",
      s: "s1",
      c: "sofa",
      u: "ben",
      on: true,
    });
    const seats = room().getByRole("listitem");
    await expect.element(seats.nth(1)).toHaveClass("is-speaking");
    await expect.element(seats.nth(2)).toMatchTextContent("Stumm");
    await page.getByRole("button", { name: "Optionen für Ben" }).click();
    await expect
      .element(page.getByRole("button", { name: "Profil", exact: true }))
      .toBeVisible();
  });

  it("asks for a free seat by key and follows what the server says", async () => {
    await show(1000);
    await page.getByRole("radio", { name: "Raum" }).click();
    page.getByRole("button", { name: "Platz 8 nehmen" }).element().focus();
    await userEvent.keyboard("{Enter}");
    expect(gateway.send.mock.calls).toEqual([
      [{ op: "sig", t: "seat", s: "s1", c: "sofa", seat: 7 }],
    ]);
    expect(onSeats()[0]).toBe("Rafi");
    moves("self", 7);
    await expect.poll(() => onSeats()[7]).toBe("Rafi");
    expect(onSeats()[0]).toBe("Platz 1 nehmen");
    // The button is gone; the keyboard goes on from the own seat.
    expect(room().element().children[7]!.contains(document.activeElement)).toBe(
      true,
    );
  });

  it.each([
    { motion: "system", gliding: 1 },
    { motion: "reduce", gliding: 0 },
  ] as const)("moves people as motion is wanted: %o", async (each) => {
    useInterfacePreferences.setState({ motion: each.motion });
    await show(1000);
    await page.getByRole("radio", { name: "Raum" }).click();
    let gliding = 0;
    const seats = new MutationObserver(() => {
      gliding += room().element().children[5]!.getAnimations().length;
    });
    seats.observe(room().element(), { childList: true });
    moves("mia", 5);
    await expect.poll(() => onSeats()[5]).toBe("Mia");
    expect(Math.min(gliding, 1)).toBe(each.gliding);
  });

  it("makes way for a camera and comes back after it", async () => {
    await show(1000);
    await page.getByRole("radio", { name: "Raum" }).click();
    useVoice.setState({
      participants: { mia: { pubs: ["v"] } },
    } as unknown as Partial<ReturnType<typeof useVoice.getState>>);
    await expect
      .element(page.getByRole("radio", { name: "Fokus" }))
      .toBeVisible();
    expect(page.getByRole("radio", { name: "Raum" }).query()).toBeNull();
    expect(room().query()).toBeNull();
    useVoice.setState({ participants: {} });
    await expect.element(room()).toBeVisible();
  });

  it("is not there without a seat for everyone", async () => {
    await show(1000);
    await page.getByRole("radio", { name: "Raum" }).click();
    snapshot({ self: undefined, mia: undefined, ben: undefined });
    await expect
      .element(page.getByRole("list", { name: "Bühne" }))
      .toBeVisible();
    expect(page.getByRole("radio").query()).toBeNull();
  });

  it("is a list in seat order where the stage is narrow", async () => {
    await page.viewport(390, 800);
    snapshot({ self: 3, mia: 1, ben: 0 });
    await show(390);
    await page.getByRole("button", { name: "Ansicht: Raster" }).click();
    await page.getByRole("menuitemradio", { name: "Raum" }).click();
    await expect
      .element(page.getByRole("button", { name: "Platz 3 nehmen" }))
      .toBeVisible();
    expect(onSeats().slice(0, 5)).toEqual([
      "Ben",
      "Mia",
      "Platz 3 nehmen",
      "Rafi",
      "Platz 5 nehmen",
    ]);
    const tops = [...room().element().children].map(
      (seat) => seat.getBoundingClientRect().top,
    );
    expect(tops).toEqual([...tops].sort((a, b) => a - b));
    expect(new Set(tops).size).toBe(12);
  });
});
