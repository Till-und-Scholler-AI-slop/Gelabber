// The server's banner behind its name (GEL-130), measured on the pixels
// Chromium draws: the name stays readable over a white banner in each theme.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, expect, it, onTestFinished, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { useSession } from "../auth/store.ts";
import type { ServerDetail } from "../servers/types.ts";
import { contrast } from "../theme/model.ts";
import { BUILTIN_THEMES } from "../theme/presets.ts";
import { applyDefinition } from "../theme/theme.ts";
import { ChannelSidebar } from "./ChannelSidebar.tsx";

const SERVER: ServerDetail = {
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  banner_url: null,
  description: "",
  role_choice: false,
  join_approval: false,
  join_request_prompt: null,
  join_message_required: false,
  needs_rules: false,
  rail_folder: null,
  stats_since: "2026-12-21T00:00:00Z",
  adult: false,
  adult_notice: false,
  accent: null,
  whiteboard: true,
  webhooks: true,
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "jonas",
  created_at: "2026-12-01T00:00:00Z",
  role: "member",
  permissions: ["create_invites"],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

beforeEach(() => {
  // No fade from the theme before: the first picture has the final colours.
  const still = document.createElement("style");
  still.textContent = "* { transition: none !important; }";
  document.head.append(still);
  onTestFinished(() => still.remove());
  useSession.setState({
    status: "authenticated",
    user: {
      id: "lena",
      email: "lena@example.com",
      name: "Lena",
      username: "lena",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-12-01T00:00:00Z",
      locale: "de",
    },
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(() =>
      Promise.resolve(
        new Response("[]", { headers: { "Content-Type": "application/json" } }),
      ),
    ),
  );
});
afterEach(() => {
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
  applyDefinition(BUILTIN_THEMES[0]!, false, { remember: false });
});

async function mount(server: ServerDetail) {
  const router = createRouter({
    routeTree: createRootRoute({
      component: () => (
        <div className="workspace">
          <ChannelSidebar server={server} activeChannelId={undefined} />
        </div>
      ),
    }),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByRole("heading", { name: server.name }))
    .toBeVisible();
}

/** The header's colours: the most frequent one, and the lightest. */
async function drawn() {
  const header = document.querySelector(".server-sidebar-heading")!;
  const base64 = await page.screenshot({
    element: header,
    base64: true,
    save: false,
  });
  const png = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  const image = await createImageBitmap(new Blob([png]));
  const canvas = new OffscreenCanvas(image.width, image.height);
  const context = canvas.getContext("2d")!;
  context.drawImage(image, 0, 0);
  const { data } = context.getImageData(0, 0, image.width, image.height);
  const counts = new Map<string, number>();
  for (let i = 0; i < data.length; i += 4) {
    const color = `#${[...data.slice(i, i + 3)]
      .map((part) => part.toString(16).padStart(2, "0"))
      .join("")}`;
    counts.set(color, (counts.get(color) ?? 0) + 1);
  }
  const colors = [...counts]
    .sort((a, b) => b[1] - a[1])
    .map(([color]) => color);
  const lightest = colors.reduce((a, b) =>
    contrast(a, "#000000") >= contrast(b, "#000000") ? a : b,
  );
  return { background: colors[0]!, lightest };
}

it.each(BUILTIN_THEMES)(
  "keeps the name readable over a white banner in $id",
  async (theme) => {
    const canvas = new OffscreenCanvas(960, 320);
    const context = canvas.getContext("2d")!;
    context.fillStyle = "#ffffff";
    context.fillRect(0, 0, 960, 320);
    const banner_url = URL.createObjectURL(await canvas.convertToBlob());
    onTestFinished(() => URL.revokeObjectURL(banner_url));
    const banner = new Image();
    banner.src = banner_url;
    await banner.decode();
    applyDefinition(theme, false, { remember: false });
    await mount({ ...SERVER, banner_url });
    const { background, lightest } = await drawn();
    expect(lightest).toBe("#ffffff");
    expect(contrast(lightest, background)).toBeGreaterThanOrEqual(4.5);
  },
);

it("leaves the header of a server without a banner as it was", async () => {
  const theme = BUILTIN_THEMES.find(({ id }) => id === "light")!;
  applyDefinition(theme, false, { remember: false });
  await mount({ ...SERVER, banner_url: null });
  expect((await drawn()).background).toBe(theme.colors.panel.toLowerCase());
});
