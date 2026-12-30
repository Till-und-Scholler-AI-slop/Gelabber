// GEL-321: the member list shows roles. Online members are listed under
// their highest role shown apart, names take their highest role's colour
// where the theme reads it as text, else the role's dot follows the name.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Profiler } from "react";
import { flushSync } from "react-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { formatUntil } from "../i18n/format.ts";
import { InServer } from "../people/InServer.tsx";
import { closeListingCard, useListingCardTarget } from "../people/requests.ts";
import type { Member, ServerDetail, ServerRole } from "../servers/types.ts";
import {
  contrast,
  contrastFloors,
  derivedColors,
  sidebarPalette,
  ROLE_HEX,
} from "../theme/model.ts";
import { BUILTIN_THEMES } from "../theme/presets.ts";
import { applyDefinition } from "../theme/theme.ts";
import {
  applyVoiceJoin,
  applyVoiceSnap,
  resetVoiceRoster,
} from "../voice/roster.ts";
import {
  applyPresence,
  applyPresenceSnap,
  resetLiveStores,
} from "../ws/live.ts";
import { MemberPanel } from "./MemberPanel.tsx";
import { setMemberPanelHidden } from "./memberPanelState.ts";
import {
  fakeChannel,
  fakeMember,
  fakeRole,
} from "../servers/fixtures.testing.ts";

const SERVER = "s1";
const at = "2026-12-01T00:00:00Z";

const member = (user_id: string, role_ids: string[] = []): Member =>
  fakeMember(user_id, user_id, {
    role_ids,
    status_text: null,
    accent_color: null,
    avatar_decoration: null,
  });

const role = (
  id: string,
  position: number,
  hoist: boolean,
  color: ServerRole["color"] = "blue",
): ServerRole => fakeRole(id, id, { color, position, hoist });

function server(members: Member[], roles: ServerRole[]): ServerDetail {
  return {
    default_notify_level: "all",
    id: SERVER,
    name: "Team",
    owner_id: "Ada",
    icon_url: null,
    created_at: at,
    role: "member",
    permissions: [],
    member_permissions: [],
    categories: [],
    channels: [],
    members,
    roles,
    emoji: [],
    welcome: null,
    directory_join_mode: null,
    channel_notices: [],
    forums: true,
    rules: null,
  } as unknown as ServerDetail;
}

async function show(members: Member[], roles: ServerRole[]) {
  setMemberPanelHidden(false);
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <div style={{ display: "flex", height: 600, width: 1400 }}>
        <MemberPanel server={server(members, roles)} />
      </div>
    </QueryClientProvider>,
  );
}

const panel = () => page.getByRole("complementary", { name: "Mitglieder" });
const headings = () =>
  [...panel().element().querySelectorAll("h3")].map((h) => h.textContent);
const nameOf = (name: string) =>
  panel()
    .element()
    .querySelector<HTMLElement>(`[aria-label^="Profil von ${name}"] strong`)!;

afterEach(() => {
  resetLiveStores();
  resetVoiceRoster();
  closeListingCard();
});

it("says a member's username on hover (GEL-269)", async () => {
  await show([member("Ada")], []);
  await expect
    .element(page.getByRole("button", { name: "Profil von Ada, Inhaber" }))
    .toHaveAttribute("title", "Profil von Ada, Inhaber, @ada");
});

// GEL-98: the tag is part of the row's name; a click on it opens the
// server's listing card in place of the profile.
it("shows a member's server tag, which opens its server", async () => {
  const tag = { server_id: "s-film", text: "FILM", emoji: "🎬" };
  await show([{ ...member("Ada"), tag }, member("Bob")], []);
  const chip = page.getByTitle("Server-Tag FILM: Server ansehen");
  await expect.element(chip).toHaveTextContent("🎬FILM");
  expect(chip.elements()).toHaveLength(1);
  await expect
    .element(
      page.getByRole("button", {
        name: "Profil von Ada, Inhaber, Server-Tag FILM",
      }),
    )
    .toBeVisible();

  await userEvent.click(chip);
  expect(useListingCardTarget.getState().serverId).toBe("s-film");
  expect(page.getByRole("dialog").elements()).toHaveLength(0);
});

// GEL-111: a row's dot shows the member's own presence, not the group's,
// and each presence has a shape of its own.
it("counts nobody while most members are on their way (GEL-1013)", async () => {
  setMemberPanelHidden(false);
  const partial = { ...server([member("Ada")], []), members_left_out: true };
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <div style={{ display: "flex", height: 600, width: 1400 }}>
        <MemberPanel
          server={partial as ServerDetail}
          // For someone who is still missing, not for the owner alone.
          channel={fakeChannel("c1", { limited: true, member_ids: ["Bea"] })}
        />
      </div>
    </QueryClientProvider>,
  );
  await expect
    .poll(() => panel().element().textContent)
    .toBe("MitgliederWird geladen …");
});

describe("member list presence dots", () => {
  const dotOf = (name: string) =>
    panel()
      .element()
      .querySelector<HTMLElement>(
        `[aria-label^="Profil von ${name}"] .gel-presence-dot`,
      )!;

  it("shows do not disturb inside Online, and away, offline as such", async () => {
    applyPresence(SERVER, "Ada", "o");
    applyPresence(SERVER, "Bob", "d");
    applyPresence(SERVER, "Cy", "i");
    await show([member("Ada"), member("Bob"), member("Cy"), member("Dee")], []);
    await expect
      .element(page.getByRole("button", { name: "Profil von Dee" }))
      .toBeVisible();
    expect(headings()).toEqual(["Online 2", "Abwesend 1", "Offline 1"]);
    expect(
      ["Ada", "Bob", "Cy", "Dee"].map((name) => dotOf(name).title),
    ).toEqual(["Online", "Nicht stören", "Abwesend", "Offline"]);
    expect(dotOf("Bob")).toHaveClass("gel-presence-d");
    expect(dotOf("Cy")).toHaveClass("gel-presence-i");
    expect(dotOf("Dee")).toHaveClass("gel-presence-x");
  });

  it("draws every presence in a shape of its own; invisible as offline", async () => {
    applyDefinition(BUILTIN_THEMES[0]!, false, { remember: false });
    await render(
      <div>
        {(["o", "i", "d", "x", "v"] as const).map((status) => (
          <span
            key={status}
            data-status={status}
            className={`gel-presence-dot gel-presence-${status}`}
          />
        ))}
      </div>,
    );
    const shape = (status: string) =>
      getComputedStyle(document.querySelector(`[data-status="${status}"]`)!)
        .backgroundImage;
    const shapes = ["o", "i", "d", "x"].map(shape);
    expect(new Set(shapes).size).toBe(4);
    expect(shape("o")).toBe("none");
    expect(shape("v")).toBe(shape("x"));
  });
});

describe("member list roles", () => {
  it("lists online members under their highest role shown apart, by rank", async () => {
    for (const [id, status] of [
      ["Ada", "o"],
      ["Bob", "o"],
      ["Cy", "i"],
      ["Dee", "o"],
    ] as const)
      applyPresence(SERVER, id, status);
    await show(
      [
        member("Ada"),
        member("Bob", ["Moderation"]),
        member("Cy", ["Stammgäste"]),
        member("Dee", ["Stammgäste", "Leitung"]),
        member("Eve", ["Moderation"]),
      ],
      [
        role("Stammgäste", 2, true),
        role("Moderation", 1, true),
        role("Leitung", 0, false),
      ],
    );
    await expect
      .element(page.getByRole("button", { name: "Profil von Eve" }))
      .toBeVisible();
    expect(headings()).toEqual([
      "Moderation 1",
      "Stammgäste 2",
      "Online 1",
      "Offline 1",
    ]);
    // Cy is idle and keeps that in the role's group.
    expect(
      panel().element().querySelectorAll(".member-row.is-offline"),
    ).toHaveLength(1);
    // The owner carries the crown labelled "Inhaber".
    await expect
      .element(page.getByRole("button", { name: "Profil von Ada, Inhaber" }))
      .toBeVisible();
    expect(
      nameOf("Ada").querySelector(".member-owner")?.getAttribute("title"),
    ).toBe("Inhaber");
    expect(nameOf("Bob").querySelector(".member-owner")).toBeNull();
  });

  // GEL-113: moderators see whose timeout runs, and until when.
  it("marks a member with a running timeout", async () => {
    const until = new Date(Date.now() + 60 * 60_000).toISOString();
    const mark = `Auszeit bis ${formatUntil(until)}`;
    await show(
      [
        member("Ada"),
        { ...member("Bob"), timeout_until: until },
        { ...member("Cy"), timeout_until: "2000-01-01T00:00:00Z" },
      ],
      [],
    );
    await expect
      .element(page.getByRole("button", { name: `Profil von Bob, ${mark}` }))
      .toBeVisible();
    expect(
      nameOf("Bob").querySelector(".member-timeout")?.getAttribute("title"),
    ).toBe(mark);
    // An end that has passed means nothing.
    expect(nameOf("Cy").querySelector(".member-timeout")).toBeNull();
    expect(nameOf("Ada").querySelector(".member-timeout")).toBeNull();
  });

  it.each(BUILTIN_THEMES.map((theme) => [theme.id, theme] as const))(
    "colours a name only where %s reads the colour as text",
    async (_, theme) => {
      applyDefinition(theme, false, { remember: false });
      applyPresence(SERVER, "Bob", "o");
      await show(
        [member("Ada"), member("Bob", ["Stammgäste", "Moderation"])],
        [role("Moderation", 0, false, "violet"), role("Stammgäste", 1, false)],
      );
      await expect
        .element(page.getByRole("button", { name: "Profil von Bob" }))
        .toBeVisible();
      const name = nameOf("Bob");
      const text = name.querySelector<HTMLElement>(".styled-name__text")!;
      const dot = name.querySelector<HTMLElement>(".styled-name__dot")!;
      const hex = ROLE_HEX.violet;
      // The list takes a theme's own sidebar colours.
      const palette = sidebarPalette(theme) ?? theme;
      const c = palette.colors;
      const reads = [
        c.background,
        c.panel,
        c.surface,
        derivedColors(palette).hover,
      ].every((bg) => contrast(hex, bg) >= contrastFloors(palette).text);
      const rgb = (value: string) =>
        `rgb(${[1, 3, 5].map((i) => parseInt(value.slice(i, i + 2), 16)).join(", ")})`;
      expect(getComputedStyle(text).color).toBe(rgb(reads ? hex : c.text));
      expect(getComputedStyle(dot).display).toBe(
        reads ? "none" : "inline-block",
      );
      expect(getComputedStyle(dot).backgroundColor).toBe(rgb(hex));
      // Without roles a name has no colour or dot of its own.
      expect(nameOf("Ada").querySelector(".styled-name__dot")).toBeNull();
    },
  );
});

describe("member list updates", () => {
  const roles = [role("Moderation", 0, true)];
  const names = () =>
    [
      ...panel()
        .element()
        .querySelectorAll(".member-row strong > :first-child"),
    ].map((name) => name.textContent);

  /** The panel with a count of its commits. */
  async function live(first: Member[]) {
    setMemberPanelHidden(false);
    const commits = { count: 0 };
    const client = new QueryClient();
    const ui = (members: Member[]) => {
      const detail = server(members, roles);
      return (
        <QueryClientProvider client={client}>
          <InServer server={detail}>
            <div style={{ display: "flex", height: 600, width: 1400 }}>
              <Profiler id="members" onRender={() => commits.count++}>
                <MemberPanel server={detail} />
              </Profiler>
            </div>
          </InServer>
        </QueryClientProvider>
      );
    };
    const view = await render(ui(first));
    return { commits, show: (members: Member[]) => view.rerender(ui(members)) };
  }

  it("follows presence, nickname, role, join and leave", async () => {
    applyPresence(SERVER, "Bob", "o");
    const [ada, bob, cy] = ["Ada", "Bob", "Cy"].map((id) => member(id));
    const { show: update } = await live([cy!, bob!, ada!]);
    await expect.poll(headings).toEqual(["Online 1", "Offline 2"]);
    expect(names()).toEqual(["Bob", "Ada", "Cy"]);

    applyPresence(SERVER, "Ada", "o");
    await expect.poll(names).toEqual(["Ada", "Bob", "Cy"]);
    expect(headings()).toEqual(["Online 2", "Offline 1"]);

    const zora = { ...ada!, nickname: "Zora" };
    await update([cy!, bob!, zora]);
    await expect.poll(names).toEqual(["Bob", "Zora", "Cy"]);

    const mod = { ...zora, role_ids: ["Moderation"] };
    await update([cy!, bob!, mod]);
    await expect.poll(names).toEqual(["Zora", "Bob", "Cy"]);
    expect(headings()).toEqual(["Moderation 1", "Online 1", "Offline 1"]);

    await update([cy!, bob!, mod, member("Abel")]);
    await expect.poll(names).toEqual(["Zora", "Bob", "Abel", "Cy"]);

    await update([cy!, mod, member("Abel")]);
    await expect.poll(names).toEqual(["Zora", "Abel", "Cy"]);

    applyPresence(SERVER, "Ada", "x");
    await expect.poll(names).toEqual(["Abel", "Cy", "Zora"]);
  });

  it("draws nothing for the frames of other servers", async () => {
    const { commits } = await live([member("Ada"), member("Bob")]);
    const commitsOf = (frame: () => void) => {
      const before = commits.count;
      flushSync(frame);
      return commits.count - before;
    };
    const frames = (serverId: string) => [
      () => applyPresenceSnap(serverId, [{ u: "Ada", st: "o" }]),
      () => applyPresence(serverId, "Bob", "o"),
      () => applyVoiceSnap(serverId, [{ u: "Ada", c: "c1", s: true }]),
      () => applyVoiceJoin(serverId, "Bob", "c1"),
    ];
    expect(frames("s2").map(commitsOf)).toEqual([0, 0, 0, 0]);
    // The same frames of this server do count.
    for (const count of frames(SERVER).map(commitsOf))
      expect(count).toBeGreaterThan(0);
  });

  it("sorts no names again for a presence", async () => {
    await live(Array.from({ length: 200 }, (_, n) => member(`M${n}`)));
    await expect.poll(headings).toEqual(["Offline 200"]);
    const compared = vi.spyOn(Intl.Collator.prototype, "compare", "get");
    try {
      flushSync(() => applyPresence(SERVER, "M5", "o"));
      expect(headings()).toEqual(["Online 1", "Offline 199"]);
      expect(compared).not.toHaveBeenCalled();
    } finally {
      compared.mockRestore();
    }
  });
});
