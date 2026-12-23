// The channels a new server starts with are named in the reader's language
// until someone renames them (GEL-115).

import { MutationObserver, QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { setLocale } from "../i18n/locale.ts";
import { useVoice } from "../voice/voiceStore.ts";
import { getServer } from "./api.ts";
import { serverKeys, updateChannelOptions } from "./queries.ts";
import { followStarterNames, starterName } from "./starterNames.ts";
import type { ServerDetail } from "./types.ts";

const created_at = "2026-12-01T00:00:00Z";
const row = { server_id: "s1", created_at, limited: false, role_ids: [] };
const channel = (id: string, name: string, starter_key?: string) => ({
  ...row,
  id,
  name,
  starter_key,
  category_id: "text",
  kind: "text",
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
});
// As the API sends a server whose creator writes German.
const stored = {
  default_notify_level: "all",
  afk_channel_id: null,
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
  afk_timeout_s: 900,
  id: "s1",
  name: "Werkstatt",
  owner_id: "u1",
  created_at,
  role: "owner",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [
    { ...row, id: "text", name: "Textkanäle", starter_key: "text_channels" },
    { ...row, id: "own", name: "Sprachkanäle" },
  ],
  channels: [
    channel("general", "allgemein", "general"),
    channel("own", "allgemein"),
    channel("later", "neues", "from_a_newer_server"),
  ],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

let client: QueryClient;
let stop: () => void;
const detail = () => {
  const { userId, generation } = takeStamp()!;
  return serverKeys.detail(userId, generation, "s1");
};
const shown = () => {
  const { categories, channels } = client.getQueryData<ServerDetail>(detail())!;
  return [...categories, ...channels].map((each) => each.name);
};

beforeEach(async () => {
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Mira" } as never,
  });
  vi.stubGlobal("fetch", async (_url: unknown, init?: RequestInit) =>
    init?.method === "PATCH"
      ? Response.json({ error: "forbidden" }, { status: 403 })
      : Response.json(stored),
  );
  setLocale("en", { persist: false });
  client = new QueryClient();
  stop = followStarterNames(client);
  client.setQueryData(detail(), await getServer("s1"));
});
afterEach(() => {
  stop();
  setLocale("de", { persist: false });
  useVoice.setState(useVoice.getInitialState());
  vi.unstubAllGlobals();
});

const ENGLISH = [
  "Text channels",
  "Sprachkanäle",
  "general",
  "allgemein",
  "neues",
];

describe("starter names", () => {
  it("shows the reader's language, and the stored name of every other channel", () => {
    expect(shown()).toEqual(ENGLISH);
    expect(starterName("Wohnzimmer", "living_room")).toBe("Living room");
    expect(starterName("Sprachkanäle", "voice_channels")).toBe(
      "Voice channels",
    );
  });

  it("follows a language switch in servers already read and in the call", () => {
    useVoice.setState({
      serverId: "s1",
      channelId: "general",
      channelName: "general",
    });
    setLocale("de", { persist: false });
    expect(shown()).toEqual([
      "Textkanäle",
      "Sprachkanäle",
      "allgemein",
      "allgemein",
      "neues",
    ]);
    expect(useVoice.getState().channelName).toBe("allgemein");
  });

  it("is a starter channel again when its rename fails", async () => {
    const rename = new MutationObserver(
      client,
      updateChannelOptions(client, "s1"),
    ).mutate({ id: "general", patch: { name: "news", starter_key: "" } });
    await vi.waitFor(() => expect(shown()).toContain("news"));
    // A renamed channel keeps its name in every language.
    setLocale("de", { persist: false });
    expect(shown()).toContain("news");
    setLocale("en", { persist: false });
    await expect(rename).rejects.toMatchObject({ code: "forbidden" });
    expect(shown()).toEqual(ENGLISH);
    setLocale("de", { persist: false });
    expect(shown()[2]).toBe("allgemein");
  });
});
