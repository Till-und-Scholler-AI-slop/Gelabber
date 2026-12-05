import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { ServerDetail } from "../servers/types.ts";

const session = vi.hoisted(() => ({ joinVoice: vi.fn() }));
vi.mock("./session.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./session.ts")>()),
  joinVoice: session.joinVoice,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: ReactNode }) => <a>{children}</a>,
  useNavigate: () => () => Promise.resolve(),
}));

import "../index.css";
import "./room.css";
import { VoiceRoom } from "./VoiceRoom.tsx";

beforeEach(() => session.joinVoice.mockClear());

const server = (permissions: string[]) =>
  ({
    id: "s1",
    name: "Spieleabend",
    role: "member",
    permissions,
    members: [],
    roles: [],
    channels: [],
    categories: [],
  }) as unknown as ServerDetail;

const room = (permissions: string[], width?: number) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <div data-testid="page" style={{ width }}>
        <VoiceRoom
          server={server(permissions)}
          channelId="sofa"
          channelName="Sofa"
        />
      </div>
    </QueryClientProvider>,
  );

const seats = (container: Element) => [
  ...container.querySelectorAll<HTMLElement>(".voice-room-seat-join"),
];

describe("free seats of a voice channel", () => {
  it('join as "Beitreten" does, anywhere on the seat', async () => {
    const screen = await room(["join_voice"]);
    await expect
      .element(screen.getByRole("button", { name: "Beitreten" }))
      .toBeVisible();
    // Nobody there: three seats, each saying what a click on it does.
    const all = seats(screen.container);
    expect(all.map((seat) => seat.textContent)).toEqual([
      "Beitreten",
      "Beitreten",
      "Beitreten",
    ]);

    await userEvent.click(all[1]!);
    expect(session.joinVoice.mock.calls).toEqual([
      [{ serverId: "s1", channelId: "sofa", channelName: "Sofa" }],
    ]);

    // The whole seat is the target, its dashed circle too.
    const seat = screen.container.querySelector(".voice-room-seat")!;
    const circle = seat
      .querySelector(".voice-room-seat-circle")!
      .getBoundingClientRect();
    const box = seat.getBoundingClientRect();
    await userEvent.click(seat, {
      position: {
        x: circle.x - box.x + circle.width / 2,
        y: circle.y - box.y + circle.height / 2,
      },
    });
    expect(session.joinVoice).toHaveBeenCalledTimes(2);
  });

  it("leave the keyboard and screen readers the one way in", async () => {
    const screen = await room(["join_voice"]);
    // One button of that name, not four (strict: more than one throws).
    const join = screen.getByRole("button", { name: "Beitreten", exact: true });
    await expect.element(join).toBeVisible();
    expect(join.elements()).toHaveLength(1);
    expect(seats(screen.container)).not.toContain(join.element());
    // Tab reaches that button, and on through the room never a seat.
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement).toBe(join.element());
    const reached: Element[] = [];
    while (
      document.activeElement &&
      screen.container.contains(document.activeElement) &&
      reached.length < 20
    ) {
      reached.push(document.activeElement);
      await userEvent.keyboard("{Tab}");
    }
    expect(seats(screen.container).length).toBeGreaterThan(0);
    for (const seat of seats(screen.container))
      expect(reached).not.toContain(seat);
  });

  it("are not there without the permission to join", async () => {
    const screen = await room([]);
    await expect
      .element(screen.getByText("Keine Berechtigung für Sprachkanäle."))
      .toBeVisible();
    expect(seats(screen.container)).toEqual([]);
    expect(screen.container.querySelector(".voice-room-seat")).toBeNull();
    expect(
      screen.getByRole("button", { name: "Beitreten" }).elements(),
    ).toEqual([]);
  });
});

// Design review F21 (GEL-512): opening the chat beside the stage made the
// three free seats wrap, and "Beitreten" dropped by a card. The way in
// comes before the seats, so it stays where it is.
describe("the way into an empty voice channel", () => {
  it("stays in place however narrow the stage", async () => {
    await page.viewport(1280, 800);
    const screen = await room(["join_voice"], 744);
    const join = screen.getByRole("button", { name: "Beitreten", exact: true });
    await expect.element(join).toBeVisible();
    const seat = screen.container.querySelector(".voice-room-seat")!;
    expect(join.element().getBoundingClientRect().bottom).toBeLessThan(
      seat.getBoundingClientRect().top,
    );
    const wide = join.element().getBoundingClientRect().top;
    // The stage at its minimum beside the chat: the seats wrap.
    screen.getByTestId("page").element().setAttribute("style", "width: 468px");
    const rows = () =>
      new Set(
        [...screen.container.querySelectorAll(".voice-room-seat")].map(
          (element) => element.getBoundingClientRect().top,
        ),
      ).size;
    await expect.poll(rows).toBe(2);
    expect(join.element().getBoundingClientRect().top).toBe(wide);
  });
});
