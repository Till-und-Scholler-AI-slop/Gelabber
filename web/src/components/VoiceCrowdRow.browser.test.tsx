// Who sits in a voice channel, in the channel list (GEL-165): the camera
// mark, and a busy channel as one row of avatars. Fed by the gateway's
// frames, with the app's stylesheet.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { InterfacePreferences } from "../interface/InterfacePreferences.tsx";
import { useInterfacePreferences } from "../interface/preferences.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { applyVoiceSig, resetVoiceRoster } from "../voice/roster.ts";
import { useSpeakingStore } from "../voice/speaking.ts";
import type { VoiceEntry } from "../ws/protocol.ts";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  // A plain link with the row's attributes, without the router.
  Link: (props: Record<string, unknown>) => (
    <a
      href="#channel"
      {...Object.fromEntries(
        Object.entries(props).filter(
          ([name]) => name !== "to" && name !== "params",
        ),
      )}
    />
  ),
  useNavigate: () => () => Promise.resolve(),
}));

import { ChannelList } from "./ChannelSidebar.tsx";
import { useOpenCrowds, useSidebarRows } from "./voiceRows.ts";

const NAMES = "Ada Bob Cem Dora Emil Finn Greta Hana Ida Jan Kim Lea".split(
  " ",
);
const created_at = "2026-09-13T00:00:00Z";
const server: ServerDetail = {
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
  name: "Spieleabend",
  owner_id: "u1",
  created_at,
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [
    {
      id: "sofa",
      server_id: "s1",
      category_id: null,
      name: "Sofa",
      kind: "voice",
      created_at,
      limited: false,
      role_ids: [],
      user_limit: null,
      audio_quality: "standard",
      topic: null,
      content_warning: null,
    },
  ],
  members: NAMES.map(
    (name) => ({ user_id: name, name, avatar_url: null }) as Member,
  ),
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

/** The gateway's snapshot: the first `count` people sit in "Sofa". */
function seated(
  count: number,
  flags: Record<string, Partial<VoiceEntry>> = {},
) {
  applyVoiceSig({
    op: "sig",
    t: "r",
    s: "s1",
    snap: NAMES.slice(0, count).map((u) => ({
      u,
      c: "sofa",
      v: false,
      ...flags[u],
    })),
  });
}

function speaking(...names: string[]) {
  useSpeakingStore.setState({
    call: "s1/sofa",
    users: Object.fromEntries(names.map((name) => [name, true as const])),
  });
}

const noop = () => {};
function Sidebar() {
  return (
    <div className="channel-sidebar" style={{ height: 560 }}>
      <InterfacePreferences />
      <ChannelList
        server={server}
        rows={useSidebarRows(server)}
        activeChannelId="sofa"
        voiceChannelId="sofa"
        liveChannels={{}}
        manageChannels={false}
        onEditChannel={noop}
        onDuplicateChannel={() => {}}
        onCreateChannel={noop}
        onEditCategory={noop}
        onOpenProfile={noop}
        onSetStatus={noop}
        onChannelNotifications={noop}
        onCategoryNotifications={noop}
      />
    </div>
  );
}
const mount = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Sidebar />
    </QueryClientProvider>,
  );

const person = (name: string) =>
  page.getByRole("button", { name: new RegExp(`^${name}`) });
const crowd = (label: string | RegExp) =>
  page.getByRole("button", { name: label });
const faces = () =>
  [...document.querySelectorAll(".sidebar-crowd .gel-avatar")].map(
    (face) =>
      `${face.textContent}${face.classList.contains("is-speaking") ? "*" : ""}`,
  );

beforeEach(() => {
  resetVoiceRoster();
  useOpenCrowds.setState({}, true);
  useSpeakingStore.setState({ call: null, users: {} });
  useInterfacePreferences
    .getState()
    .patch({ participantNames: false, motion: "system" });
});

describe("a person's camera in the channel list", () => {
  it("shows beside the name from the snapshot, and as it goes on and off", async () => {
    seated(2, { Ada: { v: true } });
    await mount();
    await expect.element(person("Ada")).toHaveAccessibleName(/Kamera an$/);
    await expect.element(person("Bob")).toHaveAccessibleName(/Bob$/);
    const camera = (u: string, t: "p" | "u") =>
      applyVoiceSig({ op: "sig", t, s: "s1", c: "sofa", u, k: "v" });
    camera("Ada", "u");
    camera("Bob", "p");
    await expect.element(person("Ada")).toHaveAccessibleName(/Ada$/);
    await expect.element(person("Bob")).toHaveAccessibleName(/Kamera an$/);
  });
});

describe("a busy voice channel in the channel list", () => {
  it("names up to 8 people and shows more than that as avatars", async () => {
    seated(8);
    await mount();
    await expect.element(person("Hana")).toBeVisible();
    seated(9);
    await expect.element(crowd("9 Personen")).toBeVisible();
    await expect.element(person("Hana")).not.toBeInTheDocument();
    expect(faces()).toEqual(["A", "B", "C", "D", "E", "F", "G", "H", "+1"]);
  });

  it("opens the names and folds them again, by keyboard too", async () => {
    seated(9);
    await mount();
    await crowd("9 Personen").click();
    await expect.element(person("Ida")).toBeVisible();
    await expect
      .element(crowd("9 Personen"))
      .toHaveAttribute("aria-expanded", "true");
    expect(faces()).toEqual([]);
    // The same button, so the focus is still on it.
    await userEvent.keyboard("{Enter}");
    await expect.element(person("Ida")).not.toBeInTheDocument();
    await expect.element(crowd("9 Personen")).toHaveFocus();
  });

  it("is the arrow keys' next stop after its channel", async () => {
    seated(12);
    await mount();
    await userEvent.tab();
    await expect
      .element(page.getByRole("link", { name: "Sofa" }))
      .toHaveFocus();
    await userEvent.keyboard("{ArrowDown}");
    await expect.element(crowd("12 Personen")).toHaveFocus();
  });

  it("puts who is live first and keeps the Live mark", async () => {
    seated(12, { Lea: { s: true, ls: 1 } });
    await mount();
    await expect.element(crowd("12 Personen, Live")).toBeVisible();
    expect(faces()).toEqual(["L", "A", "B", "C", "D", "E", "F", "G", "+4"]);
    expect(document.querySelector(".sidebar-participant-live")).not.toBeNull();
  });

  it("rings who speaks, the +n for someone behind it, and nobody muted", async () => {
    seated(12, { Cem: { m: true } });
    await mount();
    speaking("Bob", "Cem", "Kim");
    await expect.element(crowd("12 Personen, 2 sprechen")).toBeVisible();
    expect(faces()).toEqual(["A", "B*", "C", "D", "E", "F", "G", "H", "+4*"]);
  });

  it("keeps the avatars still with less motion", async () => {
    seated(12);
    await mount();
    speaking("Bob");
    await expect.element(crowd("12 Personen, 1 spricht")).toBeVisible();
    const moving = () =>
      crowd(/Personen/)
        .element()
        .getAnimations({ subtree: true }).length;
    await expect.poll(moving).toBeGreaterThan(0);
    useInterfacePreferences.getState().patch({ motion: "reduce" });
    await expect.poll(moving).toBe(0);
  });

  it("names everyone with the setting on", async () => {
    useInterfacePreferences.getState().patch({ participantNames: true });
    seated(9);
    await mount();
    await expect.element(person("Ida")).toBeVisible();
    await expect.element(crowd("9 Personen")).not.toBeInTheDocument();
  });
});
