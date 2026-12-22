// GEL-174: who manages channels moves channels and categories for everyone,
// by dragging, with the keyboard and from the row's menu.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { ServerDetail } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  /** What `GET /servers/{id}` answers. */
  server: null as unknown,
  /** The moves the API got, as "a > X after b". */
  sent: [] as string[],
  refuse: false,
}));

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
vi.mock("../messages/useBadge.ts", () => ({
  useBadge: () => ({ count: 0, dot: false }),
  useBadges: () => new Map(),
}));
vi.mock("../servers/api.ts", async (importOriginal) => {
  const answer = (sent: string, move: ListMove) => {
    fixture.sent.push(sent);
    if (fixture.refuse) return Promise.reject(new Error("refused"));
    fixture.server = withMove(fixture.server as ServerDetail, move);
    return Promise.resolve(null);
  };
  return {
    ...(await importOriginal<typeof import("../servers/api.ts")>()),
    getServer: () => Promise.resolve(fixture.server),
    listServers: () => Promise.resolve([]),
    moveChannel: (id: string, to: ChannelPlace) =>
      answer(`${id} > ${to.category} after ${to.after}`, {
        kind: "channel",
        id,
        to,
      }),
    moveCategory: (id: string, after: string | null) =>
      answer(`${id} after ${after}`, { kind: "category", id, after }),
  };
});

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import {
  withMove,
  type ChannelPlace,
  type ListMove,
} from "../servers/channelMoves.ts";
import { listed, serverOf } from "../servers/channelMoves.testing.ts";
import {
  collapsedIn,
  useCollapsedCategories,
} from "../servers/collapsedCategories.ts";
import { serverKeys, useServer } from "../servers/queries.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import { ChannelList } from "./ChannelSidebar.tsx";
import { isMac } from "./shellShortcuts.ts";
import { clearToasts, useToasts } from "./toasts.ts";
import { useSidebarRows } from "./voiceRows.ts";
import "../index.css";

function List({ server }: { server: ServerDetail }) {
  const noop = () => {};
  return (
    <ChannelList
      server={server}
      rows={useSidebarRows(server)}
      activeChannelId={undefined}
      voiceChannelId={null}
      liveChannels={{}}
      manageChannels={server.permissions.includes("manage_channels")}
      onEditChannel={noop}
      onDuplicateChannel={noop}
      onCreateChannel={noop}
      onEditCategory={noop}
      onOpenProfile={noop}
      onSetStatus={noop}
      onChannelNotifications={noop}
      onCategoryNotifications={noop}
    />
  );
}
function Sidebar() {
  const { data } = useServer("s1");
  return data ? <List server={data} /> : null;
}

let client: QueryClient;
const detail = () => serverKeys.detail("me", scopeGeneration(), "s1");
async function show(server: ServerDetail) {
  fixture.server = server;
  client = new QueryClient();
  client.setQueryData(detail(), server);
  await render(
    <QueryClientProvider client={client}>
      {/* The tests run without Tailwind, whose class places the rows. */}
      <style>{".relative { position: relative }"}</style>
      <div style={{ width: 240, height: 500, display: "flex" }}>
        <Sidebar />
      </div>
    </QueryClientProvider>,
  );
  await expect.poll(() => shown()).not.toEqual([]);
}
/** The list's names from top to bottom, categories as "[X]". */
const shown = () =>
  [
    ...document.querySelectorAll<HTMLElement>(
      ".channel-row-name, .sidebar-category-name",
    ),
  ]
    .sort(
      (a, b) => a.getBoundingClientRect().top - b.getBoundingClientRect().top,
    )
    .map((name) =>
      name.className === "channel-row-name"
        ? name.textContent
        : `[${name.textContent}]`,
    );
const said = () => document.querySelector('[role="status"]')?.textContent;
const line = () => document.querySelector(".sidebar-drop-line");
const channel = (name: string) =>
  page.getByRole("link", { name, exact: true }).element() as HTMLElement;
const category = (name: string) =>
  page.getByRole("button", { name, exact: true }).element() as HTMLElement;
const mod = isMac() ? "Meta" : "Control";
const press = (arrow: "ArrowUp" | "ArrowDown") =>
  userEvent.keyboard(`{${mod}>}{Shift>}{${arrow}}{/Shift}{/${mod}}`);
const folded = () => collapsedIn(useCollapsedCategories.getState(), "me", "s1");

beforeEach(() => {
  fixture.sent = [];
  fixture.refuse = false;
  clearToasts();
  useVoice.setState({ ...IDLE_VOICE });
  useVoiceRoster.setState({ byServer: {}, live: {}, watches: {}, calls: {} });
  useCollapsedCategories.setState({ byUser: {} });
  useSession.setState({
    user: { id: "me" } as ReturnType<typeof useSession.getState>["user"],
  });
});
afterEach(() => useSession.setState({ user: null }));

describe("the keyboard", () => {
  it("moves the focused channel on into the next category and says where", async () => {
    await show(serverOf("t | X: a b | Y:"));
    channel("a").focus();
    await press("ArrowDown");
    await expect.poll(shown).toEqual(["t", "[X]", "b", "a", "[Y]"]);
    expect(said()).toBe("Position 2 von 2 in X");
    await press("ArrowDown");
    await expect.poll(shown).toEqual(["t", "[X]", "b", "[Y]", "a"]);
    expect(said()).toBe("Position 1 von 1 in Y");
    // At the end of the list the key does nothing.
    await press("ArrowDown");
    expect(document.activeElement).toBe(channel("a"));
    expect(fixture.sent).toEqual(["a > X after b", "a > Y after null"]);
  });

  it("moves a channel out of all categories", async () => {
    await show(serverOf("t | X: a"));
    channel("a").focus();
    await press("ArrowUp");
    await expect.poll(shown).toEqual(["t", "a", "[X]"]);
    expect(said()).toBe("Position 2 von 2 ohne Kategorie");
    expect(fixture.sent).toEqual(["a > null after t"]);
  });

  it("moves the focused category with its channels", async () => {
    await show(serverOf("t | X: a | Y: b"));
    category("Y").focus();
    await press("ArrowUp");
    await expect.poll(shown).toEqual(["t", "[Y]", "b", "[X]", "a"]);
    expect(document.activeElement).toBe(category("Y"));
    expect(said()).toBe("Position 1 von 2");
    expect(fixture.sent).toEqual(["Y after null"]);
  });

  it("opens a folded category the channel goes into", async () => {
    useCollapsedCategories.setState({ byUser: { me: { s1: ["Y"] } } });
    await show(serverOf("t | X: a | Y: b"));
    channel("a").focus();
    await press("ArrowDown");
    await expect.poll(shown).toEqual(["t", "[X]", "[Y]", "a", "b"]);
    expect(document.activeElement).toBe(channel("a"));
  });

  it("says that a limited category does not change who sees the channel", async () => {
    const server = serverOf("t | X: a");
    server.categories[0]!.limited = true;
    await show(server);
    channel("t").focus();
    await press("ArrowDown");
    await expect
      .poll(said)
      .toBe("Position 1 von 2 in X. Wer den Kanal sieht, ändert sich nicht.");
    await press("ArrowDown");
    await expect.poll(said).toBe("Position 2 von 2 in X");
  });

  it("puts the channel back when the server refuses", async () => {
    fixture.refuse = true;
    await show(serverOf("t u"));
    channel("t").focus();
    await press("ArrowDown");
    await expect
      .poll(() => useToasts.getState().toasts.map((toast) => toast.message))
      .toEqual([expect.stringContaining("Nicht verschoben.")]);
    await expect.poll(shown).toEqual(["t", "u"]);
  });
});

describe("the menu", () => {
  const entry = (name: string) => page.getByRole("menuitem", { name });

  it("moves a channel and dims what leads nowhere", async () => {
    await show(serverOf("t u"));
    await userEvent.click(channel("t"), { button: "right" });
    await expect.element(entry("Nach oben")).toBeDisabled();
    await entry("Nach unten").click();
    await expect.poll(shown).toEqual(["u", "t"]);
    expect(said()).toBe("Position 2 von 2 ohne Kategorie");
  });

  it("moves a category", async () => {
    await show(serverOf("| X: a | Y:"));
    await userEvent.click(category("X"), { button: "right" });
    await entry("Nach unten").click();
    await expect.poll(shown).toEqual(["[Y]", "[X]", "a"]);
  });
});

describe("dragging", () => {
  /** The heights at which the drop line showed. */
  function watchLine() {
    const tops: string[] = [];
    const watch = new MutationObserver(() => {
      const top =
        document.querySelector<HTMLElement>(".sidebar-drop-line")?.style.top;
      if (top && tops.at(-1) !== top) tops.push(top);
    });
    watch.observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
    });
    return () => {
      watch.disconnect();
      return tops;
    };
  }

  it("puts a channel into another category, where a line marks the place", async () => {
    await show(serverOf("t | X: a b | Y: c"));
    const lines = watchLine();
    await userEvent.dragAndDrop(channel("a"), channel("c"), {
      targetPosition: { x: 40, y: 30 },
    });
    // t 36, X 34, a 36, b 36, Y 34, c 36
    expect(lines().at(-1)).toBe("212px");
    await expect.poll(shown).toEqual(["t", "[X]", "b", "[Y]", "c", "a"]);
    expect(line()).toBeNull();
    expect(document.querySelector(".is-dragged")).toBeNull();
    expect(said()).toBe("Position 2 von 2 in Y");
    expect(fixture.sent).toEqual(["a > Y after c"]);
  });

  it("puts a category before another one", async () => {
    await show(serverOf("| X: a | Y: b"));
    await userEvent.dragAndDrop(category("Y"), category("X"), {
      targetPosition: { x: 40, y: 4 },
    });
    await expect.poll(shown).toEqual(["[Y]", "b", "[X]", "a"]);
    expect(fixture.sent).toEqual(["Y after null"]);
  });

  it("leaves a channel let go beside its own place, and a click opens it", async () => {
    await show(serverOf("t u"));
    await userEvent.dragAndDrop(channel("t"), channel("u"), {
      targetPosition: { x: 40, y: 4 },
    });
    expect(shown()).toEqual(["t", "u"]);
    expect(fixture.sent).toEqual([]);
    const clicked = vi.fn((event: MouseEvent) => event.preventDefault());
    channel("t").addEventListener("click", clicked);
    await userEvent.click(channel("t"));
    expect(clicked).toHaveBeenCalledOnce();
  });

  /** A drag event at the middle of `over`, as the browser sends them. */
  const send = (type: string, over: HTMLElement, data: DataTransfer) => {
    const box = over.getBoundingClientRect();
    over.dispatchEvent(
      new DragEvent(type, {
        bubbles: true,
        cancelable: true,
        dataTransfer: data,
        clientX: box.left + 20,
        clientY: box.top + box.height / 2,
      }),
    );
  };

  it("opens a folded category it is held over, until the drag leaves it", async () => {
    useCollapsedCategories.setState({ byUser: { me: { s1: ["X", "Y"] } } });
    await show(serverOf("t | X: a | Y: b"));
    const data = new DataTransfer();
    send("dragstart", channel("t"), data);
    await expect
      .poll(() => document.querySelector(".is-dragged"))
      .not.toBeNull();
    send("dragover", category("X"), data);
    await expect.poll(folded).toEqual(["Y"]);
    await expect.poll(shown).toContain("a");
    send("dragover", category("Y"), data);
    await expect.poll(folded).toEqual([]);
    await expect.poll(shown).toContain("b");
    send("drop", channel("b"), data);
    // Y took the channel; X folds again.
    await expect.poll(folded).toEqual(["X"]);
    expect(fixture.sent).toHaveLength(1);
    expect(fixture.sent[0]).toMatch(/^t > Y /);
  });

  it("leaves a finger its long press", async () => {
    await show(serverOf("t u"));
    channel("t").dispatchEvent(
      new PointerEvent("pointerdown", { bubbles: true, pointerType: "touch" }),
    );
    const event = new DragEvent("dragstart", {
      bubbles: true,
      cancelable: true,
      dataTransfer: new DataTransfer(),
    });
    channel("t").dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
  });
});

describe("no moves", () => {
  const offersNone = async (server: ServerDetail) => {
    await show(server);
    channel("t").focus();
    await press("ArrowDown");
    await userEvent.click(channel("t"), { button: "right" });
    await expect
      .element(page.getByRole("menuitem", { name: "Link kopieren" }))
      .toBeInTheDocument();
    expect(
      page.getByRole("menuitem", { name: "Nach unten" }).elements(),
    ).toEqual([]);
    expect(document.querySelector('[draggable="true"]')).toBeNull();
    expect(fixture.sent).toEqual([]);
    expect(listed(client.getQueryData<ServerDetail>(detail())!)).toBe("t u");
  };

  it("offers a member none", () =>
    offersNone({ ...serverOf("t u"), role: "member", permissions: [] }));

  // Remove in v0.32.
  it("offers none on a v0.30 server, which keeps no order", () => {
    const server = serverOf("t u");
    delete server.rail_folder;
    return offersNone(server);
  });
});
