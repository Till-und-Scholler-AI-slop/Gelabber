// The category and channel dialogs as an admin drives them (GEL-95): which
// role lists they send, and when "Auch auf … übertragen" reaches the
// category's channels.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, onTestFinished, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type {
  Category,
  Channel,
  ServerDetail,
  ServerRole,
} from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  createCategory: vi.fn(),
  updateCategory: vi.fn(),
  applyCategoryAccess: vi.fn(),
  createChannel: vi.fn(),
  updateChannel: vi.fn(),
  createTag: vi.fn(),
  updateTag: vi.fn(),
  deleteTag: vi.fn(),
  listWebhooks: vi.fn(),
  navigate: vi.fn(),
}));

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => fixture.navigate,
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  createCategory: fixture.createCategory,
  updateCategory: fixture.updateCategory,
  applyCategoryAccess: fixture.applyCategoryAccess,
  createChannel: fixture.createChannel,
  updateChannel: fixture.updateChannel,
  listWebhooks: fixture.listWebhooks,
}));
vi.mock("../forums/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../forums/api.ts")>()),
  createTag: fixture.createTag,
  updateTag: fixture.updateTag,
  deleteTag: fixture.deleteTag,
}));

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import { useNewInList } from "../servers/newChannel.ts";
import { useToasts } from "./toasts.ts";
import { CategoryDialog, ChannelDialog } from "./ServerDialogs.tsx";

afterEach(() => {
  for (const call of Object.values(fixture)) call.mockReset();
});

const created_at = "2026-12-01T00:00:00Z";
const role = (id: string, name: string, position: number): ServerRole => ({
  id,
  server_id: "s1",
  name,
  color: "blue",
  color2: null,
  icon: null,
  permissions: [],
  position,
  hoist: false,
  mentionable: false,
  self_assignable: false,
  description: null,
  created_at,
});
// Planung: seen by Moderation, everyone who sees it talks.
const planung: Category = {
  id: "cat",
  server_id: "s1",
  name: "Planung",
  created_at,
  limited: true,
  role_ids: ["r-mod"],
  send_limited: false,
  send_role_ids: [],
};
const channel = (
  id: string,
  category_id: string | null,
  access: string[] | null,
  send: string[] | null = null,
): Channel => ({
  id,
  server_id: "s1",
  category_id,
  name: id,
  kind: "text",
  created_at,
  limited: access !== null,
  role_ids: access ?? [],
  user_limit: null,
  audio_quality: "standard",
  send_limited: send !== null,
  send_role_ids: send ?? [],
});
const server = (channels: Channel[]): ServerDetail => ({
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
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "lena",
  created_at,
  role: "owner",
  permissions: ["manage_channels"],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [planung, { ...planung, id: "other", name: "Anderes" }],
  channels,
  members: [],
  roles: [role("r-mod", "Moderation", 0), role("r-reg", "Stammgäste", 1)],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  rules: null,
});
// "termine" matches Planung; "lager" is open, "laut" lets only Stammgäste
// talk; "anderswo" differs but lies in another category.
const channels = [
  channel("termine", "cat", ["r-mod"]),
  channel("lager", "cat", null),
  channel("laut", "cat", ["r-mod"], ["r-reg"]),
  channel("anderswo", "other", null),
];

async function open(node: ReactNode) {
  const screen = await render(
    <QueryClientProvider client={new QueryClient()}>
      {node}
    </QueryClientProvider>,
  );
  return { screen };
}

type Screen = Awaited<ReturnType<typeof open>>["screen"];

/** Opens a role field's checklist, clicks one row, and closes it again. */
async function pick(screen: Screen, field: string, row: string) {
  const trigger = screen.getByRole("button", { name: field, exact: true });
  await userEvent.click(trigger);
  await userEvent.click(screen.getByRole("checkbox", { name: row }));
  await userEvent.click(trigger);
}

const save = (screen: Screen, name = "Speichern") =>
  userEvent.click(screen.getByRole("button", { name, exact: true }));

describe("the category dialog sends its role lists", () => {
  it("creates a category limited to the chosen roles", async () => {
    fixture.createCategory.mockResolvedValue({ ...planung, id: "neu" });
    const { screen } = await open(
      <CategoryDialog
        server={server([])}
        state={{ mode: "create" }}
        onClose={() => {}}
      />,
    );
    await userEvent.fill(screen.getByLabelText("Name"), "Team");
    await pick(screen, "Zugriff", "Moderation");
    await pick(screen, "Schreiben und Sprechen", "Stammgäste");
    await save(screen, "Erstellen");

    await vi.waitFor(() =>
      expect(fixture.createCategory).toHaveBeenCalledExactlyOnceWith("s1", {
        name: "Team",
        limited: true,
        role_ids: ["r-mod"],
        send_limited: true,
        send_role_ids: ["r-reg"],
      }),
    );
  });
});

describe("the category dialog with Nur Inhaber (GEL-99)", () => {
  it("offers Nur Inhaber, sends it as limited without roles, and has no single members", async () => {
    fixture.createCategory.mockResolvedValue({ ...planung, id: "neu" });
    const { screen } = await open(
      <CategoryDialog
        server={server([])}
        state={{ mode: "create" }}
        onClose={() => {}}
      />,
    );
    await userEvent.fill(screen.getByLabelText("Name"), "Leitung");
    await pick(screen, "Zugriff", "Nur Inhaber");
    expect(document.body.textContent).not.toContain("Einzelne Mitglieder");
    expect(document.body.textContent).not.toContain("Sehen den Kanal");
    await save(screen, "Erstellen");

    await vi.waitFor(() =>
      expect(fixture.createCategory).toHaveBeenCalledExactlyOnceWith("s1", {
        name: "Leitung",
        limited: true,
        role_ids: [],
      }),
    );
  });
});

describe("Auch auf … übertragen", () => {
  async function editPlanung() {
    fixture.updateCategory.mockResolvedValue(planung);
    fixture.applyCategoryAccess.mockResolvedValue(null);
    return open(
      <CategoryDialog
        server={server(channels)}
        state={{ mode: "edit", category: planung }}
        onClose={() => {}}
      />,
    );
  }

  it("lists exactly the channels that differ, and leaves them alone unchecked", async () => {
    const { screen } = await editPlanung();
    const box = screen.getByRole("checkbox", {
      name: "Auch auf 2 Kanäle übertragen",
    });
    await expect.element(box).not.toBeChecked();
    const listed = [
      ...document.querySelectorAll(".category-apply__channels li"),
    ];
    expect(listed.map((li) => li.textContent)).toEqual(["lager", "laut"]);

    await userEvent.fill(screen.getByLabelText("Name"), "Termine");
    await save(screen);

    await vi.waitFor(() =>
      expect(fixture.updateCategory).toHaveBeenCalledExactlyOnceWith("cat", {
        name: "Termine",
      }),
    );
    expect(fixture.applyCategoryAccess).not.toHaveBeenCalled();
  });

  it("follows the form: a channel that now matches drops out of the list", async () => {
    const { screen } = await editPlanung();
    await pick(screen, "Schreiben und Sprechen", "Stammgäste");
    // "laut" now matches; "termine" no longer does.
    await expect
      .element(
        screen.getByRole("checkbox", { name: "Auch auf 2 Kanäle übertragen" }),
      )
      .toBeInTheDocument();
    const listed = [
      ...document.querySelectorAll(".category-apply__channels li"),
    ];
    expect(listed.map((li) => li.textContent)).toEqual(["termine", "lager"]);
  });

  it("applies to exactly the listed channels once checked, after saving the category", async () => {
    const { screen } = await editPlanung();
    await pick(screen, "Schreiben und Sprechen", "Stammgäste");
    await userEvent.click(
      screen.getByRole("checkbox", { name: "Auch auf 2 Kanäle übertragen" }),
    );
    await save(screen);

    await vi.waitFor(() =>
      expect(fixture.applyCategoryAccess).toHaveBeenCalledExactlyOnceWith(
        "cat",
        ["termine", "lager"],
      ),
    );
    expect(fixture.updateCategory).toHaveBeenCalledExactlyOnceWith("cat", {
      send_limited: true,
      send_role_ids: ["r-reg"],
    });
    expect(fixture.updateCategory.mock.invocationCallOrder[0]).toBeLessThan(
      fixture.applyCategoryAccess.mock.invocationCallOrder[0]!,
    );
  });

  it("applies without a PATCH when only the checkbox changed", async () => {
    const { screen } = await editPlanung();
    await userEvent.click(
      screen.getByRole("checkbox", { name: "Auch auf 2 Kanäle übertragen" }),
    );
    await save(screen);

    await vi.waitFor(() =>
      expect(fixture.applyCategoryAccess).toHaveBeenCalledExactlyOnceWith(
        "cat",
        ["lager", "laut"],
      ),
    );
    expect(fixture.updateCategory).not.toHaveBeenCalled();
  });
});

describe("a new channel in a category", () => {
  async function createIn(categoryId: string | null) {
    fixture.createChannel.mockImplementation((_server, input) =>
      Promise.resolve({ ...channel("neu", input.category_id, null), ...input }),
    );
    return open(
      <ChannelDialog
        server={server(channels)}
        state={{ mode: "create", categoryId }}
        onClose={() => {}}
      />,
    );
  }
  const shown = (screen: Screen, field: string) =>
    screen.getByRole("button", { name: field, exact: true }).element()
      .textContent;

  it("shows the category's lists and sends them", async () => {
    const { screen } = await createIn("cat");
    expect(shown(screen, "Zugriff")).toBe("Moderation");
    expect(shown(screen, "Schreiben")).toBe("Alle, die den Kanal sehen");
    await userEvent.fill(screen.getByLabelText("Name"), "neu");
    await save(screen, "Erstellen");

    await vi.waitFor(() =>
      expect(fixture.createChannel).toHaveBeenCalledExactlyOnceWith("s1", {
        name: "neu",
        kind: "text",
        category_id: "cat",
        limited: true,
        role_ids: ["r-mod"],
        member_ids: [],
        send_limited: false,
        send_role_ids: [],
      }),
    );
  });

  it("follows the category chosen in the dialog until a list is edited", async () => {
    const { screen } = await createIn(null);
    expect(shown(screen, "Zugriff")).toBe("Alle Mitglieder");
    await userEvent.selectOptions(screen.getByLabelText("Kategorie"), "cat");
    expect(shown(screen, "Zugriff")).toBe("Moderation");

    await pick(screen, "Zugriff", "Stammgäste");
    await userEvent.selectOptions(screen.getByLabelText("Kategorie"), "");
    expect(shown(screen, "Zugriff")).toBe("Moderation, Stammgäste");
  });
});

describe("duplicating a channel (GEL-178)", () => {
  const secret: Channel = {
    ...channel("leitung", "cat", ["r-mod"], ["r-reg"]),
    member_ids: ["u7"],
    topic: "Nur für **uns**",
    content_warning: "spoiler",
  };
  const members = [{ user_id: "u7", name: "Ben", role_ids: [] } as never];
  const duplicate = (source: Channel, others: Channel[] = []) => {
    fixture.createChannel.mockImplementation((_server, input) =>
      Promise.resolve({ ...channel("neu", input.category_id, null), ...input }),
    );
    return open(
      <ChannelDialog
        server={{ ...server([source, ...others]), members }}
        state={{ mode: "duplicate", channel: source }}
        onClose={() => {}}
      />,
    );
  };
  const name = (screen: Screen) => screen.getByLabelText("Name");
  const IN_USE = "Es gibt schon einen Kanal mit diesem Namen";

  it("shows what is copied and creates it limited from the start", async () => {
    const { screen } = await duplicate(secret);
    await expect.element(name(screen)).toHaveValue("leitung-2");
    await expect.element(screen.getByLabelText("Kategorie")).toHaveValue("cat");
    await expect
      .element(screen.getByRole("button", { name: "Zugriff", exact: true }))
      .toHaveTextContent("Moderation, Ben");
    await expect
      .element(screen.getByRole("button", { name: "Schreiben", exact: true }))
      .toHaveTextContent("Stammgäste");
    // Another category does not take the copied access away.
    await userEvent.selectOptions(screen.getByLabelText("Kategorie"), "");
    // The dialog is taller than the window here.
    await userEvent.type(name(screen), "{Enter}");
    await vi.waitFor(() =>
      expect(fixture.createChannel).toHaveBeenCalledExactlyOnceWith("s1", {
        name: "leitung-2",
        kind: "text",
        category_id: null,
        limited: true,
        role_ids: ["r-mod"],
        member_ids: ["u7"],
        send_limited: true,
        send_role_ids: ["r-reg"],
        topic: "Nur für **uns**",
        content_warning: "spoiler",
      }),
    );
    await vi.waitFor(() =>
      expect(fixture.navigate).toHaveBeenCalledExactlyOnceWith({
        to: "/s/$serverId/c/$channelId",
        params: { serverId: "s1", channelId: "neu" },
      }),
    );
    expect(fixture.updateChannel).not.toHaveBeenCalled();
  });

  it("counts on where the name is taken, by either kind and in any case", async () => {
    const { screen } = await duplicate(channel("plan", null, null), [
      channel("plan-2", null, null),
      { ...channel("PLAN-3", null, null), kind: "voice" },
    ]);
    await expect.element(name(screen)).toHaveValue("plan-4");
  });

  it("makes a text channel of a voice channel, without its limit", async () => {
    const { screen } = await duplicate({
      ...channel("Lounge", null, null),
      kind: "voice",
      user_limit: 5,
    });
    await expect
      .element(screen.getByLabelText("Benutzerlimit"))
      .toHaveValue("5");
    await userEvent.click(screen.getByRole("radio", { name: /^Text/ }));
    await expect
      .element(screen.getByLabelText("Benutzerlimit"))
      .not.toBeInTheDocument();
    await save(screen, "Erstellen");
    await vi.waitFor(() => expect(fixture.navigate).toHaveBeenCalled());
    expect(fixture.updateChannel).not.toHaveBeenCalled();
  });

  it("keeps the channel and says so when only its voice settings fail", async () => {
    useToasts.setState({ toasts: [] });
    useSession.setState({
      status: "authenticated",
      user: { id: "lena" } as never,
    });
    onTestFinished(() =>
      useSession.setState({ status: "unknown", user: null }),
    );
    fixture.updateChannel.mockRejectedValue(new Error("offline"));
    const { screen } = await duplicate({
      ...channel("Lounge", null, null),
      kind: "voice",
      user_limit: 5,
    });
    await save(screen, "Erstellen");
    await vi.waitFor(() => expect(useNewInList.getState().wanted).toBe("neu"));
    expect(fixture.updateChannel).toHaveBeenCalledExactlyOnceWith("neu", {
      user_limit: 5,
      audio_quality: "standard",
    });
    expect(useToasts.getState().toasts).toHaveLength(1);
  });

  it("stays where the user went before the server answered", async () => {
    const { screen } = await duplicate(channel("plan", null, null));
    let respond: (created: Channel) => void = () => {};
    fixture.createChannel.mockReturnValue(
      new Promise((resolve) => (respond = resolve)),
    );
    await save(screen, "Erstellen");
    await vi.waitFor(() => expect(fixture.createChannel).toHaveBeenCalled());
    const before = window.location.href;
    window.history.pushState(null, "", "/elsewhere");
    try {
      respond(channel("neu", null, null));
      await new Promise((done) => setTimeout(done, 0));
      expect(fixture.navigate).not.toHaveBeenCalled();
    } finally {
      window.history.replaceState(null, "", before);
    }
  });

  it("hints at a name in use, and saves it", async () => {
    const { screen } = await duplicate(channel("plan", null, null), [
      { ...channel("Lounge", null, null), kind: "voice" },
    ]);
    await expect.element(name(screen)).not.toHaveAccessibleDescription();
    await userEvent.fill(name(screen), "LOUNGE");
    await expect
      .element(name(screen))
      .toHaveAccessibleDescription(`Wird gespeichert als #lounge · ${IN_USE}`);
    await expect.element(name(screen)).not.toBeInvalid();
    await save(screen, "Erstellen");
    await vi.waitFor(() => expect(fixture.createChannel).toHaveBeenCalled());
  });

  it("does not count a channel's own name while it is edited", async () => {
    const plan = channel("plan", null, null);
    const { screen } = await open(
      <ChannelDialog
        server={server([plan, channel("notizen", null, null)])}
        state={{ mode: "edit", channel: plan }}
        onClose={() => {}}
      />,
    );
    await expect.element(name(screen)).not.toHaveAccessibleDescription();
    await userEvent.fill(name(screen), "notizen");
    await expect.element(name(screen)).toHaveAccessibleDescription(IN_USE);
  });
});

describe("editing a voice channel (GEL-158)", () => {
  const lounge = (over: Partial<Channel> = {}): Channel => ({
    ...channel("lounge", null, null),
    kind: "voice",
    user_limit: null,
    audio_quality: "standard",
    ...over,
  });
  const edit = async (ch: Channel) => {
    fixture.updateChannel.mockResolvedValue(ch);
    const onClose = vi.fn();
    const { screen } = await open(
      <ChannelDialog
        server={server([ch])}
        state={{ mode: "edit", channel: ch }}
        onClose={onClose}
      />,
    );
    return { screen, onClose };
  };
  const limit = (screen: Screen) => screen.getByLabelText("Benutzerlimit");
  const quality = (screen: Screen) => screen.getByLabelText("Audioqualität");

  it("sends a user limit and an audio quality, with what the quality costs", async () => {
    const { screen } = await edit(lounge());
    await expect.element(limit(screen)).toHaveValue("");
    await userEvent.fill(limit(screen), "5");
    await userEvent.selectOptions(quality(screen), "Musik");
    await expect
      .element(quality(screen))
      .toHaveAccessibleDescription(/256 kbit\/s.*„Original \/ Musik“/);
    await save(screen);
    await vi.waitFor(() =>
      expect(fixture.updateChannel).toHaveBeenCalledExactlyOnceWith("lounge", {
        name: "lounge",
        category_id: null,
        user_limit: 5,
        audio_quality: "music",
      }),
    );
  });

  it("lifts the limit with an empty field and leaves the rest out", async () => {
    const { screen } = await edit(
      lounge({ user_limit: 5, audio_quality: "high" }),
    );
    await expect.element(limit(screen)).toHaveValue("5");
    await expect.element(quality(screen)).toHaveValue("high");
    await userEvent.clear(limit(screen));
    await save(screen);
    await vi.waitFor(() =>
      expect(fixture.updateChannel).toHaveBeenCalledExactlyOnceWith("lounge", {
        name: "lounge",
        category_id: null,
        user_limit: null,
      }),
    );
  });

  it("takes no limit outside 1 to 99", async () => {
    const { screen, onClose } = await edit(lounge());
    for (const value of ["0", "100", "-3", "1.5", "drei"]) {
      await userEvent.fill(limit(screen), value);
      await save(screen);
      await expect
        .element(
          screen.getByText(
            "Gib eine Zahl von 1 bis 99 ein oder lass das Feld leer.",
          ),
        )
        .toBeVisible();
    }
    expect(onClose).not.toHaveBeenCalled();
    expect(fixture.updateChannel).not.toHaveBeenCalled();
  });

  it("offers neither on a text channel", async () => {
    const { screen } = await edit(channel("chat", null, null));
    await expect.element(screen.getByLabelText("Kategorie")).toBeVisible();
    expect(limit(screen).query()).toBeNull();
    expect(quality(screen).query()).toBeNull();
  });
});

describe("editing a channel", () => {
  it("moved into a category, keeps its access and sends no role lists", async () => {
    fixture.updateChannel.mockResolvedValue(channel("frei", "cat", null));
    const { screen } = await open(
      <ChannelDialog
        server={server([...channels, channel("frei", null, null)])}
        state={{ mode: "edit", channel: channel("frei", null, null) }}
        onClose={() => {}}
      />,
    );
    await userEvent.selectOptions(screen.getByLabelText("Kategorie"), "cat");
    expect(
      screen.getByRole("button", { name: "Zugriff", exact: true }).element()
        .textContent,
    ).toBe("Alle Mitglieder");
    await save(screen);

    await vi.waitFor(() =>
      expect(fixture.updateChannel).toHaveBeenCalledExactlyOnceWith("frei", {
        name: "frei",
        category_id: "cat",
      }),
    );
  });
});

describe("the content warning (GEL-264)", () => {
  const open_ = async (server: ServerDetail) => {
    const chat = { ...channel("chat", null, null), content_warning: null };
    fixture.updateChannel.mockResolvedValue(chat);
    return open(
      <ChannelDialog
        server={server}
        state={{ mode: "edit", channel: chat }}
        onClose={() => {}}
      />,
    );
  };

  it("sends what the channel warns of", async () => {
    const { screen } = await open_({ ...server([]), adult: false });
    const field = screen.getByLabelText("Inhaltswarnung");
    await expect.element(field).toHaveValue("");
    await userEvent.selectOptions(field, "18+");
    await save(screen);
    await vi.waitFor(() =>
      expect(fixture.updateChannel).toHaveBeenCalledExactlyOnceWith("chat", {
        name: "chat",
        category_id: null,
        content_warning: "adult",
      }),
    );
  });

  // remove in v0.33
  it("is not offered on a v0.31 server, which knows none", async () => {
    const { screen } = await open_(server([]));
    await expect.element(screen.getByLabelText("Name")).toBeVisible();
    expect(screen.getByLabelText("Inhaltswarnung").query()).toBeNull();
  });
});

describe("the topic (GEL-186)", () => {
  const known = (id: string, topic: string | null): Channel => ({
    ...channel(id, null, null),
    topic,
  });
  const PLAN = "0190f7a2-0000-7000-8000-00000000000a";
  const plan: Channel = { ...known(PLAN, null), name: "plan" };
  const field = (screen: Screen) =>
    screen.getByRole("combobox", { name: "Thema" });
  const edit = async (topic: string | null) => {
    const onClose = vi.fn();
    const chat = known("chat", topic);
    fixture.updateChannel.mockResolvedValue(chat);
    const { screen } = await open(
      <ChannelDialog
        server={server([chat, plan])}
        state={{ mode: "edit", channel: chat }}
        onClose={onClose}
      />,
    );
    return { screen, onClose };
  };

  it("shows channels by name and sends a changed topic with their ids", async () => {
    const { screen } = await edit(`Siehe <#${PLAN}>`);
    await expect.element(field(screen)).toHaveValue("Siehe #plan");
    await userEvent.fill(field(screen), "**Alles** aus #plan\nund mehr ");
    await save(screen);
    await vi.waitFor(() =>
      expect(fixture.updateChannel).toHaveBeenCalledExactlyOnceWith("chat", {
        name: "chat",
        category_id: null,
        topic: `**Alles** aus <#${PLAN}>\nund mehr`,
      }),
    );
  });

  it("clears the topic with an empty field", async () => {
    const { screen } = await edit("Alt");
    await userEvent.clear(field(screen));
    await save(screen);
    await vi.waitFor(() =>
      expect(fixture.updateChannel).toHaveBeenCalledExactlyOnceWith("chat", {
        name: "chat",
        category_id: null,
        topic: "",
      }),
    );
  });

  it("stays out of a change of something else", async () => {
    const { screen } = await edit("Alt");
    await userEvent.fill(screen.getByLabelText("Name"), "neu");
    await save(screen);
    await vi.waitFor(() =>
      expect(fixture.updateChannel).toHaveBeenCalledExactlyOnceWith("chat", {
        name: "neu",
        category_id: null,
      }),
    );
  });

  it("takes at most 1024 characters", async () => {
    await page.viewport(1000, 1200);
    const { screen, onClose } = await edit(null);
    await userEvent.fill(field(screen), "x".repeat(1025));
    await expect
      .element(screen.getByText("1025 / 1024 Zeichen"))
      .toHaveClass("ui-field-error");
    await save(screen);
    expect(onClose).not.toHaveBeenCalled();
    expect(fixture.updateChannel).not.toHaveBeenCalled();
  });

  it("goes with a new channel", async () => {
    fixture.createChannel.mockResolvedValue(known("neu", "Worum es geht"));
    const { screen } = await open(
      <ChannelDialog
        server={server([])}
        state={{ mode: "create", categoryId: null }}
        onClose={() => {}}
      />,
    );
    await userEvent.fill(screen.getByLabelText("Name"), "neu");
    await userEvent.fill(field(screen), "Worum es geht");
    await save(screen, "Erstellen");
    await vi.waitFor(() =>
      expect(fixture.createChannel).toHaveBeenCalledExactlyOnceWith(
        "s1",
        expect.objectContaining({ name: "neu", topic: "Worum es geht" }),
      ),
    );
  });

  // remove in v0.32
  it("is not offered on a v0.30 server, which knows none", async () => {
    const { screen } = await open(
      <ChannelDialog
        server={server(channels)}
        state={{ mode: "create", categoryId: null }}
        onClose={() => {}}
      />,
    );
    await expect.element(screen.getByLabelText("Name")).toBeVisible();
    expect(field(screen).query()).toBeNull();
  });
});

describe("a forum (GEL-272)", () => {
  const hilfe: Channel = {
    ...channel("hilfe", null, null),
    kind: "forum",
    topic: "Eine Frage je Beitrag",
    tags: [
      { id: "t1", name: "Technik", emoji: "🎧" },
      { id: "t2", name: "Regeln", emoji: null },
    ],
  };
  const create = (forums: boolean) =>
    open(
      <ChannelDialog
        server={{ ...server([]), forums }}
        state={{ mode: "create", categoryId: null }}
        onClose={() => {}}
      />,
    );
  const kind = (screen: Screen) =>
    screen.getByRole("radio", { name: /^Forum/ });
  const tagNames = (screen: Screen) =>
    screen.getByRole("textbox", { name: "Name des Tags" });

  // remove in v0.33
  it("is offered only by a server that has them", async () => {
    const { screen } = await create(false);
    await expect
      .element(screen.getByRole("radio", { name: /^Text/ }))
      .toBeVisible();
    expect(kind(screen).query()).toBeNull();
    const { screen: newer } = await create(true);
    await expect.element(kind(newer).last()).toBeVisible();
  });

  it("is created with its guideline, then gets its tags and the switch", async () => {
    fixture.createChannel.mockResolvedValue({ ...hilfe, tags: [] });
    fixture.updateChannel.mockResolvedValue(hilfe);
    fixture.createTag.mockResolvedValue(hilfe.tags![0]);
    const { screen } = await create(true);
    await userEvent.click(kind(screen));
    await userEvent.fill(
      screen.getByLabelText("Name", { exact: true }),
      "hilfe",
    );
    await userEvent.fill(
      screen.getByRole("combobox", { name: "Leitfaden" }),
      "Eine Frage je Beitrag",
    );
    const add = screen.getByRole("button", { name: "Tag hinzufügen" });
    await userEvent.click(add);
    await userEvent.keyboard("Technik");
    await userEvent.click(add);
    await userEvent.click(
      screen.getByRole("switch", { name: "Neue Beiträge brauchen einen Tag" }),
    );
    await save(screen, "Erstellen");
    await vi.waitFor(() =>
      expect(fixture.createTag).toHaveBeenCalledExactlyOnceWith("hilfe", {
        name: "Technik",
        emoji: null,
      }),
    );
    expect(fixture.createChannel).toHaveBeenCalledExactlyOnceWith(
      "s1",
      expect.objectContaining({
        kind: "forum",
        name: "hilfe",
        topic: "Eine Frage je Beitrag",
      }),
    );
    expect(fixture.updateChannel).toHaveBeenCalledExactlyOnceWith("hilfe", {
      require_tag: true,
    });
  });

  /** The bodies of the PATCH requests of the channel "hilfe", sent by the
   * real API call. */
  async function patches(): Promise<unknown[]> {
    const api =
      await vi.importActual<typeof import("../servers/api.ts")>(
        "../servers/api.ts",
      );
    fixture.updateChannel.mockImplementation(api.updateChannel);
    const bodies: unknown[] = [];
    vi.stubGlobal("fetch", (url: string, init?: RequestInit) => {
      if (init?.method === "PATCH" && url.endsWith("/channels/hilfe"))
        bodies.push(JSON.parse(String(init.body)));
      return Promise.resolve(Response.json({ ...hilfe, csrf_token: "t" }));
    });
    onTestFinished(() => {
      vi.unstubAllGlobals();
    });
    return bodies;
  }
  const needsTag = (screen: Screen) =>
    screen.getByRole("switch", { name: "Neue Beiträge brauchen einen Tag" });

  it("asks the server for a tag on each post when it is created so", async () => {
    const bodies = await patches();
    fixture.createChannel.mockResolvedValue(hilfe);
    const { screen } = await create(true);
    await userEvent.click(kind(screen));
    await userEvent.fill(
      screen.getByLabelText("Name", { exact: true }),
      "hilfe",
    );
    await userEvent.click(needsTag(screen));
    await save(screen, "Erstellen");
    await expect.poll(() => bodies).toEqual([{ require_tag: true }]);
  });

  it.each([true, false])(
    "saves the switch for a tag on each post: %s",
    async (on) => {
      const bodies = await patches();
      const forum = { ...hilfe, ...(!on && { require_tag: true as const }) };
      const { screen } = await open(
        <ChannelDialog
          server={server([forum])}
          state={{ mode: "edit", channel: forum }}
          onClose={() => {}}
        />,
      );
      await userEvent.click(needsTag(screen));
      await save(screen, "Speichern");
      await expect
        .poll(() => bodies)
        .toEqual([expect.objectContaining({ require_tag: on })]);
    },
  );

  it("changes, removes and adds tags when it is saved", async () => {
    fixture.updateChannel.mockResolvedValue(hilfe);
    fixture.updateTag.mockResolvedValue(hilfe.tags![0]);
    fixture.deleteTag.mockResolvedValue(null);
    const { screen } = await open(
      <ChannelDialog
        server={server([hilfe])}
        state={{ mode: "edit", channel: hilfe }}
        onClose={() => {}}
      />,
    );
    await userEvent.fill(tagNames(screen).first(), "Ton");
    await userEvent.click(
      screen.getByRole("button", { name: "„Regeln“ entfernen" }),
    );
    expect(fixture.deleteTag).not.toHaveBeenCalled();
    await save(screen, "Speichern");
    await vi.waitFor(() =>
      expect(fixture.updateTag).toHaveBeenCalledExactlyOnceWith("t1", {
        name: "Ton",
      }),
    );
    expect(fixture.deleteTag).toHaveBeenCalledExactlyOnceWith("t2");
    expect(fixture.createTag).not.toHaveBeenCalled();
  });

  it("saves the other tags when someone else deleted some", async () => {
    const gone = new ApiError("not_found", 404, "");
    fixture.updateChannel.mockResolvedValue(hilfe);
    fixture.deleteTag.mockRejectedValue(gone);
    fixture.updateTag.mockRejectedValue(gone);
    fixture.createTag.mockResolvedValue({ id: "t3", name: "Neu", emoji: null });
    const { screen } = await open(
      <ChannelDialog
        server={server([hilfe])}
        state={{ mode: "edit", channel: hilfe }}
        onClose={() => {}}
      />,
    );
    await userEvent.fill(tagNames(screen).first(), "Ton");
    await userEvent.click(
      screen.getByRole("button", { name: "„Regeln“ entfernen" }),
    );
    await userEvent.click(
      screen.getByRole("button", { name: "Tag hinzufügen" }),
    );
    await userEvent.fill(tagNames(screen).last(), "Neu");
    await save(screen, "Speichern");
    await vi.waitFor(() =>
      expect(fixture.createTag).toHaveBeenCalledExactlyOnceWith("hilfe", {
        name: "Neu",
        emoji: null,
      }),
    );
    expect(fixture.updateTag).toHaveBeenCalledOnce();
  });

  it("is not saved with a tag that has no name or one twice", async () => {
    const onClose = vi.fn();
    const { screen } = await open(
      <ChannelDialog
        server={server([hilfe])}
        state={{ mode: "edit", channel: hilfe }}
        onClose={onClose}
      />,
    );
    await userEvent.fill(tagNames(screen).last(), "technik");
    await save(screen, "Speichern");
    await expect
      .element(screen.getByText("Diesen Tag gibt es schon."))
      .toBeVisible();
    await userEvent.fill(tagNames(screen).last(), "");
    await expect
      .element(screen.getByText("Gib dem Tag einen Namen."))
      .toBeVisible();
    expect(onClose).not.toHaveBeenCalled();
    expect(fixture.updateChannel).not.toHaveBeenCalled();
  });
});

describe("Integrationen in the channel dialog (GEL-337)", () => {
  const webhook = (id: string, channel_id: string, name: string) => ({
    id,
    channel_id,
    name,
    avatar_url: null,
    allow_mentions: false,
    token_end: "x9Kd",
    created_by: null,
    created_at,
  });
  const edit = (channel: Channel, webhooks?: boolean) =>
    open(
      <ChannelDialog
        server={{
          ...server([channel]),
          permissions: ["manage_channels", "manage_server"],
          webhooks,
        }}
        state={{ mode: "edit", channel }}
        onClose={() => {}}
      />,
    );
  const lager = channel("lager", null, null);

  it("lists the webhooks of this channel", async () => {
    useSession.setState({ user: { id: "lena" } as never });
    onTestFinished(() => useSession.setState({ user: null }));
    fixture.listWebhooks.mockResolvedValue([
      webhook("w1", "lager", "Build"),
      webhook("w2", "laut", "Wetter"),
    ]);
    const { screen } = await edit(lager, true);
    const section = screen.getByRole("region", { name: "Integrationen" });
    await expect.element(section.getByText("1 von 10")).toBeVisible();
    await expect
      .element(section.getByRole("button", { name: "Build bearbeiten" }))
      .toBeVisible();
    expect(section.getByText("Wetter").query()).toBeNull();
  });

  it("offers none for a voice channel or on a v0.31 server", async () => {
    for (const [one, webhooks] of [
      [{ ...lager, kind: "voice" as const }, true],
      [lager, undefined],
    ] as const) {
      const { screen } = await edit(one, webhooks);
      await expect
        .element(screen.getByRole("button", { name: "Speichern" }))
        .toBeVisible();
      expect(screen.getByText("Integrationen").query()).toBeNull();
      await screen.unmount();
    }
    expect(fixture.listWebhooks).not.toHaveBeenCalled();
  });
});
