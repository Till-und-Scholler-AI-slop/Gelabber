// Where the preview image of a Live shows to someone who has not joined
// (GEL-222): the channel list, the header of text channels, the overview.
import type { ReactNode } from "react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => vi.fn(),
  useParams: () => ({ channelId: "plaudern" }),
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
}));

import { useSession } from "../auth/store.ts";
import { ParticipantRowView } from "../components/ChannelSidebar.tsx";
import "../index.css";
import { Streams } from "../pages/CommunityOverview.tsx";
import type { Permission, ServerDetail } from "../servers/types.ts";
import { LiveHint } from "./LiveHint.tsx";
import { onLivePreviewFrame } from "./livePreviews.ts";
import { applyVoiceSig, resetVoiceRoster } from "./roster.ts";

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
    channels: [{ id: "sofa", name: "Sofa", kind: "voice" }],
  }) as unknown as ServerDetail;

/** Pictures by their width, which tells one from another. Made before the
 * tests: Chromium encodes a canvas when the page is idle, on a busy one only
 * after a second, as long as `expect.poll` waits. */
const pictures = new Map<number, Blob>();
beforeAll(async () => {
  for (const width of [16, 32]) {
    const canvas = new OffscreenCanvas(width, 9);
    canvas.getContext("2d")!.fillRect(0, 0, width, 9);
    pictures.set(width, await canvas.convertToBlob({ type: "image/jpeg" }));
  }
});

/** What the server has; null for none. */
let current: number | null = null;
const asked = vi.fn();

const sig = (t: "p" | "u", u = "jonas") =>
  applyVoiceSig({ op: "sig", t, s: "s1", c: "sofa", u, k: "s" });
const lp = (n?: number) =>
  onLivePreviewFrame({ op: "lp", s: "s1", c: "sofa", u: "jonas", n });

beforeEach(() => {
  current = null;
  asked.mockClear();
  const real = window.fetch;
  vi.spyOn(window, "fetch").mockImplementation(async (input, init) => {
    if (!String(input).includes("/live-preview")) return real(input, init);
    asked(`${init?.method ?? "GET"} ${String(input)}`);
    return current === null
      ? Response.json({ error: "not_found" }, { status: 404 })
      : new Response(pictures.get(current));
  });
  useSession.setState({ user: { id: "lena", name: "Lena" } as never });
  applyVoiceSig({ op: "sig", t: "j", s: "s1", c: "sofa", u: "jonas" });
  sig("p");
});
afterEach(() => {
  resetVoiceRoster();
  useSession.setState({ user: null });
  vi.restoreAllMocks();
});

/** The width of the picture that shows, null without one. */
const shown = (selector: string) => () => {
  const image = document.querySelector<HTMLImageElement>(`${selector} img`);
  return image ? image.naturalWidth : null;
};

describe("at the Live badge of the channel list", () => {
  const row = (options: {
    permissions?: Permission[];
    coarse?: boolean;
    userId?: string;
  }) => {
    const { permissions, coarse, userId = "jonas" } = options;
    return render(
      <>
        <button type="button">davor</button>
        <ParticipantRowView
          row={{
            kind: "participant",
            key: `p-${userId}`,
            member: {
              user_id: userId,
              name: "Jonas",
              avatar_url: null,
              server_avatar_url: null,
            },
            flags: { muted: false, deafened: false, channelId: "sofa" },
            live: true,
          }}
          server={server(permissions)}
          coarse={coarse}
          onOpenProfile={() => {}}
        />
      </>,
    );
  };
  const badge = () => page.getByText("Live", { exact: true });
  const card = shown(".live-preview-card");
  const away = () =>
    userEvent.hover(page.getByRole("button", { name: "davor" }));

  it("shows on hover, follows a new one, and goes with the Live", async () => {
    current = 16;
    await row({});
    await away();
    expect(asked).not.toHaveBeenCalled();
    await userEvent.hover(badge());
    await expect.poll(card).toBe(16);
    expect(
      document.querySelector(".live-preview-card")!.getAttribute("aria-hidden"),
    ).toBe("true");
    await expect.element(page.getByTitle("Live")).not.toBeInTheDocument();
    current = 32;
    lp(2);
    await expect.poll(card).toBe(32);
    sig("u");
    await expect.poll(card).toBeNull();
    expect(asked.mock.calls).toEqual([
      ["GET /api/channels/sofa/live-preview/jonas"],
      ["GET /api/channels/sofa/live-preview/jonas"],
    ]);
  });

  it("shows no card without a picture", async () => {
    await row({});
    await userEvent.hover(badge());
    await expect.poll(() => asked.mock.calls.length).toBe(1);
    await expect.element(page.getByTitle("Live")).toBeVisible();
    expect(document.querySelector(".ui-tooltip")).toBeNull();
    current = 16;
    lp(1);
    await expect.poll(card).toBe(16);
  });

  it("shows on the keyboard's focus; Esc puts it away", async () => {
    current = 16;
    await row({});
    await away();
    (document.querySelector("button") as HTMLElement).focus();
    await userEvent.keyboard("{Tab}");
    await expect.poll(card).toBe(16);
    await userEvent.keyboard("{Escape}");
    await expect.poll(card).toBeNull();
  });

  it("shows over the entries of the row's menu on a touch screen", async () => {
    current = 16;
    await row({ coarse: true });
    await userEvent.click(page.getByRole("button", { name: /^Jonas/ }), {
      button: "right",
    });
    await expect
      .element(page.getByRole("menuitem", { name: "Zuschauen" }))
      .toBeVisible();
    await expect.poll(shown(".shell-row-menu-intro")).toBe(16);
    lp();
    await expect.poll(shown(".shell-row-menu-intro")).toBeNull();
  });

  it.each([
    ["who may not join", () => row({ permissions: [] })],
    [
      "for the own Live",
      () => {
        sig("p", "lena");
        return row({ userId: "lena" });
      },
    ],
  ])("asks for nothing %s", async (_case, show) => {
    current = 16;
    await show();
    // The keyboard's focus asks at once, where there is something to ask.
    (document.querySelector("button") as HTMLElement).focus();
    await userEvent.keyboard("{Tab}");
    await expect
      .element(page.getByRole("button", { name: /^Jonas/ }))
      .toHaveFocus();
    expect(asked).not.toHaveBeenCalled();
    expect(document.querySelector(".ui-tooltip")).toBeNull();
  });
});

describe("in the header of a text channel", () => {
  const pill = shown(".lr-live-pill");

  it("is small in the pill, and larger on hover", async () => {
    current = 16;
    await render(<LiveHint server={server()} variant="pill" />);
    await expect.poll(pill).toBe(16);
    await userEvent.hover(document.querySelector(".live-preview-thumb")!);
    await expect.poll(shown(".live-preview-card")).toBe(16);
    lp();
    await expect.poll(pill).toBeNull();
    expect(document.querySelector(".live-preview-card")).toBeNull();
  });

  it("is not asked for where the pill is hidden or names the own Live first", async () => {
    current = 16;
    await page.viewport(500, 800);
    const narrow = await render(<LiveHint server={server()} variant="pill" />);
    await narrow.unmount();
    await page.viewport(1280, 800);
    sig("p", "lena");
    await render(<LiveHint server={server()} variant="pill" />);
    await expect.element(page.getByText(/Du und Jonas/)).toBeVisible();
    expect(asked).not.toHaveBeenCalled();
  });
});

describe("on the overview's card", () => {
  const image = () =>
    document.querySelector<HTMLImageElement>(".overview-stream__picture > img")
      ?.naturalWidth ?? null;
  const avatar = () => document.querySelector(".overview-stream__stand-in");

  it("stands where the avatar does without one, until the Live ends", async () => {
    await render(<Streams server={server()} />);
    await expect.poll(() => asked.mock.calls.length).toBe(1);
    expect(avatar()).not.toBeNull();
    current = 16;
    lp(1);
    await expect.poll(image).toBe(16);
    expect(avatar()).toBeNull();
    current = 32;
    lp(2);
    await expect.poll(image).toBe(32);
    lp();
    await expect.poll(avatar).not.toBeNull();
    expect(image()).toBeNull();
    sig("u");
    await expect
      .poll(() => document.querySelector(".overview-stream"))
      .toBeNull();
  });
});
