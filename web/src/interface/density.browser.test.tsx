// "Dichte" (GEL-236), measured on the three lists it applies to: what a
// person sees, with a mouse and under a finger.
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

import type { Member, Server, ServerDetail } from "../servers/types.ts";

vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  getServer: () => new Promise(() => {}),
  listServers: () => new Promise(() => {}),
}));
vi.mock("../components/UserPanel.tsx", () => ({ UserPanel: () => null }));

import { useSession } from "../auth/session.ts";
import { ChannelSidebar } from "../components/ChannelSidebar.tsx";
import { MemberPanel } from "../components/MemberPanel.tsx";
import { setMemberPanelHidden } from "../components/memberPanelState.ts";
import { ServerList } from "../components/ServerRail.tsx";
import { serverOf } from "../servers/channelMoves.testing.ts";
import { applyVoiceSig, resetVoiceRoster } from "../voice/roster.ts";
import { applyPresence, resetLiveStores } from "../ws/live.ts";
import { LIST_SIZES } from "./density.ts";
import { InterfacePreferences } from "./InterfacePreferences.tsx";
import {
  DENSITIES,
  useInterfacePreferences,
  type Density,
} from "./preferences.ts";
import "../index.css";

const COARSE = "(pointer: coarse)";

const member = (user_id: string, status_text: string | null = null): Member =>
  ({
    user_id,
    name: user_id,
    username: user_id,
    role: "member",
    role_ids: [],
    status_text,
  }) as unknown as Member;
// "Ada" has a status under the name: a row taller than its neighbours.
const members = [member("Ada", "Im Garten"), member("Ben"), member("Cem")];
const detail: ServerDetail = {
  ...serverOf("t | X: a sofa*"),
  members,
};
const servers = ["Wohnzimmer", "Werkbank", "Lesekreis"].map(
  (name) =>
    ({
      ...detail,
      id: name,
      name,
      rail_folder: null,
      stats_since: "2026-12-21T00:00:00Z",
      adult: false,
      adult_notice: false,
      accent: null,
      whiteboard: true,
      webhooks: true,
    }) as Server,
);

function Lists() {
  return (
    <>
      <InterfacePreferences />
      <div className="server-rail">
        <ServerList servers={servers} activeId={undefined} />
      </div>
      <ChannelSidebar server={detail} activeChannelId={undefined} />
      <MemberPanel server={detail} />
    </>
  );
}

const choose = (density: Density) =>
  useInterfacePreferences.getState().patch({ density });

async function show() {
  const router = createRouter({
    routeTree: createRootRoute({
      component: Lists,
      notFoundComponent: () => null,
    }),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      {/* The tests run without Tailwind, whose classes place the rows. */}
      <style>{`.relative { position: relative } .w-full { width: 100% }
        .sr-only { position: absolute; width: 1px; height: 1px;
          overflow: hidden; clip-path: inset(50%) }`}</style>
      <div style={{ width: 1400, height: 700, display: "flex" }}>
        <RouterProvider router={router as never} />
      </div>
    </QueryClientProvider>,
  );
  await expect.poll(() => boxes(".member-profile-button").length).toBe(3);
  await expect
    .poll(() => LABELS.filter((label) => !document.querySelector(label)))
    .toEqual([]);
}

/** The boxes of what matches, from top to bottom. */
const boxes = (selector: string) =>
  [...document.querySelectorAll(selector)]
    .map((element) => element.getBoundingClientRect())
    .sort((a, b) => a.top - b.top);
/** Height, and what is free under it up to the next box. */
const spacing = (selector: string) =>
  boxes(selector).flatMap(({ height, bottom }, i, all) =>
    all[i + 1] ? [[height, all[i + 1].top - bottom]] : [],
  );
const heights = (selector: string) => boxes(selector).map((box) => box.height);
const LABELS = [
  ".channel-row-name",
  ".sidebar-category-name",
  ".sidebar-participant-name",
  ".member-description strong",
  ".member-group-heading",
];
const fonts = () =>
  LABELS.map(
    (selector) => getComputedStyle(document.querySelector(selector)!).fontSize,
  );

const measured = () => ({
  tiles: spacing(".server-rail .server-tile")[0],
  // "a", then "sofa" of the same category.
  channel: spacing(".channel-row")[1],
  category: heights(".sidebar-category-row")[0],
  person: heights(".sidebar-participant")[0],
  // "Ben", then "Cem": rows of a name only.
  member: spacing(".member-profile-button")[1],
  underStatus: spacing(".member-profile-button")[0]?.[1],
});

beforeEach(() => {
  setMemberPanelHidden(false);
  useSession.setState({
    user: { id: "me" } as ReturnType<typeof useSession.getState>["user"],
  });
  resetVoiceRoster();
  applyVoiceSig({ op: "sig", t: "j", s: detail.id, c: "sofa", u: "Cem" });
  for (const { user_id } of members) applyPresence(detail.id, user_id, "o");
});
afterEach(() => {
  choose("comfortable");
  resetVoiceRoster();
  resetLiveStores();
  useSession.setState({ user: null });
  vi.restoreAllMocks();
});

describe("density", () => {
  it.each(DENSITIES)("places the rows of %s by its tokens", (density) => {
    document.documentElement.dataset.density = density;
    const style = getComputedStyle(document.documentElement);
    const px = (name: string) => parseFloat(style.getPropertyValue(name));
    expect({
      railGap: px("--lr-rail-gap"),
      row: px("--lr-list-row"),
      rowGap: px("--lr-list-row-gap"),
      person: px("--lr-list-person"),
      member: px("--lr-list-member"),
      groupGap: px("--lr-list-group-gap"),
    }).toEqual(LIST_SIZES[density]);
  });

  it("moves the rows of an open page, and leaves the text and icons", async () => {
    await show();
    // The spacing as it was before there was a choice.
    const comfortable = {
      tiles: [44, 16],
      channel: [34, 2],
      category: 34,
      person: 28,
      member: [42, 2],
      underStatus: 2,
    };
    await expect.poll(measured).toEqual(comfortable);
    const text = fonts();

    choose("compact");
    await expect.poll(measured).toEqual({
      tiles: [44, 12],
      channel: [30, 0],
      category: 30,
      person: 24,
      member: [38, 0],
      underStatus: 0,
    });
    expect(fonts()).toEqual(text);

    choose("spacious");
    await expect.poll(measured).toEqual({
      tiles: [44, 20],
      channel: [38, 4],
      category: 38,
      person: 32,
      member: [46, 4],
      underStatus: 4,
    });
    expect(fonts()).toEqual(text);

    choose("comfortable");
    await expect.poll(measured).toEqual(comfortable);
  });

  it.each(DENSITIES)(
    "leaves a finger at least 44px in %s, without overlaps",
    async (density) => {
      const real = window.matchMedia.bind(window);
      vi.spyOn(window, "matchMedia").mockImplementation((query) =>
        query === COARSE
          ? ({
              matches: true,
              addEventListener: () => {},
              removeEventListener: () => {},
            } as unknown as MediaQueryList)
          : real(query),
      );
      // The rules for a finger apply where they stand, so a later rule still
      // wins over them, as it does on a phone.
      const touch = [...document.styleSheets]
        .flatMap((sheet) => [...sheet.cssRules])
        .filter((rule) => rule instanceof CSSMediaRule)
        .filter((rule) => rule.conditionText === COARSE);
      expect(touch).not.toHaveLength(0);
      for (const rule of touch) rule.media.mediaText = "all";
      try {
        choose(density);
        await show();
        const targets = [
          ".server-rail .server-tile",
          ".sidebar-overview",
          ":is(.channel-row, .sidebar-category-row, .sidebar-participant)",
          ".member-profile-button",
        ];
        for (const selector of targets) {
          await expect
            .poll(() => Math.min(...heights(selector)), { message: selector })
            .toBeGreaterThanOrEqual(44);
          await expect
            .poll(() => spacing(selector).every(([, gap]) => gap >= 0), {
              message: selector,
            })
            .toBe(true);
        }
      } finally {
        for (const rule of touch) rule.media.mediaText = COARSE;
      }
    },
  );
});
