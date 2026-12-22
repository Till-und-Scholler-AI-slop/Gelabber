import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({
    children,
    className,
    role,
    params,
    "aria-label": label,
  }: {
    children?: ReactNode;
    className?: string;
    role?: string;
    params?: { area?: string };
    "aria-label"?: string;
  }) => (
    <a
      href={`#${params?.area ?? ""}`}
      className={className}
      role={role}
      aria-label={label}
    >
      {children}
    </a>
  ),
  useNavigate: () => () => Promise.resolve(),
}));
vi.mock("../feedback/queries.ts", () => ({
  useFeedbackStatus: () => ({ data: undefined }),
}));
const account = vi.hoisted(() => ({
  logout: vi.fn(async () => undefined),
  patches: [] as ProfilePatch[],
}));
vi.mock("../auth/session.ts", async (importOriginal) => {
  const original = await importOriginal<typeof import("../auth/session.ts")>();
  const { useSession } = await import("../auth/store.ts");
  return {
    ...original,
    logout: account.logout,
    // The server takes the status as it is sent.
    updateProfile: async (patch: ProfilePatch) => {
      account.patches.push(patch);
      const user = { ...useSession.getState().user!, ...patch } as User;
      useSession.setState({ user });
      return user;
    },
  };
});
// The server refuses every mode change.
vi.mock("../presence/mode.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../presence/mode.ts")>()),
  setPresenceMode: () => Promise.reject(new Error("Server nicht erreichbar.")),
}));

import { useSession } from "../auth/store.ts";
import type { ProfilePatch, User } from "../auth/types.ts";
import {
  rememberSettingsArea,
  useLastSettingsArea,
} from "../pages/lastSettingsArea.ts";
import { useVoice } from "../voice/voiceStore.ts";
import { resetPresenceMode, usePresenceMode } from "../presence/mode.ts";
import { closeAccountMenu } from "./accountMenu.ts";
import { useConfirm } from "./confirm.ts";
import { ConfirmHost } from "./ConfirmHost.tsx";
import { resetEditDrafts, setEditDraft } from "./editDrafts.ts";
import { ShortcutSheet } from "./QuickSwitcher.tsx";
import {
  closeShortcutSheet,
  useShortcutSheetOpen,
} from "./shortcutSheetOpen.ts";
import { clearToasts, useToasts } from "./toasts.ts";
import { UserPanel } from "./UserPanel.tsx";

// The sidebar while it loads and once it has loaded, each with a panel of
// its own (SidebarPlaceholder, ChannelSidebar).
function Loading() {
  return (
    <aside className="channel-sidebar">
      <UserPanel />
    </aside>
  );
}
function Loaded() {
  return (
    <aside className="channel-sidebar">
      <nav aria-label="Kanäle" />
      <UserPanel />
    </aside>
  );
}
const client = new QueryClient();
function Sidebar({ loaded }: { loaded: boolean | null }) {
  return (
    <QueryClientProvider client={client}>
      {loaded === null ? null : loaded ? <Loaded /> : <Loading />}
      <ConfirmHost />
    </QueryClientProvider>
  );
}

const signOut = () => page.getByRole("menuitem", { name: "Abmelden" });
const profile = () => page.getByRole("button", { name: /^Lena/ });

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: "lena",
      email: "lena@example.com",
      name: "Lena",
      username: "lena",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  // It is kept in the storage, which test files share.
  useLastSettingsArea.setState({ byUser: {} });
});
afterEach(() => {
  useConfirm.setState({ pending: null });
  closeAccountMenu();
  clearToasts();
  resetPresenceMode();
  resetEditDrafts();
  account.logout.mockClear();
  account.patches = [];
  localStorage.clear();
});

// GEL-210.
describe("the gear", () => {
  it("leads to Audio in a call, else to the last area, first to Appearance", async () => {
    await render(<Sidebar loaded />);
    const gear = page.getByRole("link", { name: "Einstellungen" });
    await expect.element(gear).toHaveAttribute("href", "#appearance");
    rememberSettingsArea("lena", "security");
    await expect.element(gear).toHaveAttribute("href", "#security");
    useVoice.setState({ status: "joined" });
    await expect.element(gear).toHaveAttribute("href", "#audio");
    useVoice.setState({ status: "idle" });
  });
});

// GEL-528: after a reload the placeholder's panel shows first; the
// sidebar's own takes its place once the server has loaded.
describe("the account menu", () => {
  // GEL-720: the emoji button stands before the field.
  it("opens in the status field, so typing starts at once", async () => {
    await render(<Sidebar loaded />);
    await profile().click();
    await expect
      .element(page.getByLabelText("Statustext", { exact: true }))
      .toHaveFocus();
  });

  it("stays open when the loaded sidebar's panel takes the placeholder's place", async () => {
    const screen = await render(<Sidebar loaded={false} />);
    await profile().click();
    await expect.element(signOut()).toBeVisible();
    await screen.rerender(<Sidebar loaded={true} />);
    await expect.element(page.getByRole("navigation")).toBeInTheDocument();
    await expect.element(signOut()).toBeVisible();
    await expect.element(profile()).toHaveAttribute("aria-expanded", "true");
  });

  it("is closed once no panel is left", async () => {
    const screen = await render(<Sidebar loaded={true} />);
    await profile().click();
    await expect.element(signOut()).toBeVisible();
    await screen.rerender(<Sidebar loaded={null} />);
    await expect.element(profile()).not.toBeInTheDocument();
    await screen.rerender(<Sidebar loaded={true} />);
    await expect.element(profile()).toHaveAttribute("aria-expanded", "false");
    await expect.element(signOut()).not.toBeInTheDocument();
  });
});

// GEL-206: the sheet Strg/⌘+/ opens, without knowing the key.
describe("the keyboard shortcuts", () => {
  const entry = () => page.getByRole("menuitem", { name: "Tastenkürzel" });
  const sheet = () => page.getByRole("dialog", { name: "Tastenkürzel" });
  function Sheet() {
    const open = useShortcutSheetOpen((state) => state.open);
    return <ShortcutSheet open={open} onClose={closeShortcutSheet} />;
  }
  afterEach(() => {
    closeShortcutSheet();
    vi.restoreAllMocks();
  });

  it("open from the menu, and Esc leads back to the avatar", async () => {
    await render(
      <>
        <Sidebar loaded />
        <Sheet />
      </>,
    );
    await profile().click();
    await entry().click();
    await expect.element(sheet()).toBeVisible();
    await expect.element(entry()).not.toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    await expect.element(sheet()).not.toBeInTheDocument();
    await expect.element(profile()).toHaveFocus();
  });

  it("are not offered where there is only touch, unlike the help", async () => {
    const real = window.matchMedia.bind(window);
    vi.spyOn(window, "matchMedia").mockImplementation((query) =>
      // "all" matches everywhere.
      real(query === "(hover: none) and (pointer: coarse)" ? "all" : query),
    );
    await render(<Sidebar loaded />);
    await profile().click();
    await expect
      .element(page.getByRole("menuitem", { name: "Hilfe" }))
      .toBeVisible();
    await expect.element(entry()).not.toBeInTheDocument();
  });
});

// GEL-277: a slip in the menu does not sign anyone out.
describe("signing out", () => {
  const question = () =>
    page.getByRole("alertdialog", { name: "Von Gelabber abmelden?" });
  const answer = (name: string) =>
    question().getByRole("button", { name, exact: true });
  const dontAsk = () =>
    question().getByRole("checkbox", {
      name: "Auf diesem Gerät nicht mehr fragen",
    });
  const choose = async () => {
    await profile().click();
    await signOut().click();
  };

  it("asks first, and Abbrechen leads back to the avatar", async () => {
    await render(<Sidebar loaded={true} />);
    await choose();
    await expect.element(answer("Abbrechen")).toHaveFocus();
    await dontAsk().click();
    await answer("Abbrechen").click();
    await expect.element(question()).not.toBeInTheDocument();
    await expect.element(profile()).toHaveFocus();
    expect(account.logout).not.toHaveBeenCalled();
    // Called off, the checkbox does not count either.
    await choose();
    await expect.element(dontAsk()).not.toBeChecked();
  });

  it("asks no more once told so, except with something to lose", async () => {
    await render(<Sidebar loaded={true} />);
    await choose();
    await dontAsk().click();
    await answer("Abmelden").click();
    await expect.poll(() => account.logout.mock.calls.length).toBe(1);

    await choose();
    await expect.poll(() => account.logout.mock.calls.length).toBe(2);
    await expect.element(question()).not.toBeInTheDocument();

    setEditDraft("c1", "m1", "geändert");
    await choose();
    await expect
      .element(question())
      .toHaveAccessibleDescription("Deine offene Bearbeitung geht verloren.");
    await expect.element(dontAsk()).not.toBeInTheDocument();
    expect(account.logout).toHaveBeenCalledTimes(2);
  });
});

// GEL-250: the modes are "Anwesenheit", the free text is the status.
describe("the presence modes", () => {
  it("stand under a visible heading that names their group", async () => {
    await render(<Sidebar loaded={true} />);
    await profile().click();
    await expect
      .element(page.getByText("Anwesenheit", { exact: true }))
      .toBeVisible();
    await expect
      .element(page.getByRole("group", { name: "Anwesenheit" }))
      .toBeVisible();
  });

  // GEL-199: the same lengths and words as a mute.
  it("ask how long with the lengths a mute offers", async () => {
    await render(<Sidebar loaded={true} />);
    await profile().click();
    await page.getByRole("menuitemradio", { name: "Nicht stören" }).click();
    const lengths = page
      .getByRole("group", { name: "Wie lange?" })
      .getByRole("menuitem");
    await expect.element(lengths.first()).toBeVisible();
    expect(lengths.elements().map((item) => item.textContent)).toEqual([
      "15 Minuten",
      "1 Stunde",
      "3 Stunden",
      "8 Stunden",
      "24 Stunden",
      "3 Tage",
      "Bis ich es wieder einschalte",
    ]);
  });

  it("show in the bar until when a mode lasts", async () => {
    const until = new Date(Date.now() + 60 * 60_000).toISOString();
    usePresenceMode.setState({ mode: "dnd", until });
    await render(<Sidebar loaded={true} />);
    await expect
      .poll(() => profile().element().textContent)
      .toMatch(/LenaNicht stören bis (\S+, )?\d\d:\d\d$/);
  });

  it("say so when the server refuses a change", async () => {
    await render(<Sidebar loaded={true} />);
    await profile().click();
    await page.getByRole("menuitemradio", { name: "Automatisch" }).click();
    await expect
      .poll(() => useToasts.getState().toasts.map((toast) => toast.message))
      .toEqual(["Anwesenheit nicht geändert. Server nicht erreichbar."]);
  });
});

// GEL-111: the status has an emoji and an end, set in the account menu.
describe("the status card", () => {
  const picker = page.getByRole("dialog", { name: "Emoji für deinen Status" });

  it("saves text, emoji and end together, ending today unless changed", async () => {
    await render(<Sidebar loaded={true} />);
    await profile().click();
    const end = page.getByRole("combobox", { name: "Löschen nach" });
    await expect.element(end).toHaveDisplayValue("Heute");
    expect(
      [...end.element().querySelectorAll("option")].map((o) => o.textContent),
    ).toEqual([
      "Heute",
      "15 Minuten",
      "1 Stunde",
      "3 Stunden",
      "8 Stunden",
      "24 Stunden",
      "3 Tage",
      "Nicht löschen",
    ]);
    await userEvent.fill(
      page.getByRole("textbox", { name: "Statustext" }),
      "Im Zug",
    );
    await userEvent.click(page.getByRole("button", { name: "Emoji wählen" }));
    await expect
      .element(page.getByRole("searchbox", { name: "Emoji suchen" }))
      .toBeVisible();
    await userEvent.click(
      picker.getByRole("button", { name: "grinsendes Gesicht", exact: true }),
    );
    await expect.element(picker).not.toBeInTheDocument();
    await expect
      .element(page.getByRole("button", { name: "Emoji ändern: 😀" }))
      .toBeVisible();
    const before = new Date();
    await userEvent.click(page.getByRole("button", { name: "Speichern" }));
    await expect.element(page.getByText("Gespeichert.")).toBeVisible();
    const midnight = new Date(before);
    midnight.setHours(24, 0, 0, 0);
    expect(account.patches).toEqual([
      {
        status_text: "Im Zug",
        status_emoji: "😀",
        status_until: midnight.toISOString(),
      },
    ]);
    await expect
      .poll(() => profile().element().textContent)
      .toContain("Online · 😀 Im Zug");
    // Saved to end tonight, it still says so.
    await expect.element(end).toHaveDisplayValue("Heute");
    await expect
      .element(page.getByRole("button", { name: "Speichern" }))
      .toBeDisabled();
  });

  it("has nothing to save once the saved status ends while it is open", async () => {
    const user = useSession.getState().user!;
    useSession.setState({
      user: {
        ...user,
        status_text: "Im Zug",
        status_emoji: "🚆",
        status_until: new Date(Date.now() + 90 * 60_000).toISOString(),
      },
    });
    await render(<Sidebar loaded={true} />);
    await profile().click();
    const text = page.getByRole("textbox", { name: "Statustext" });
    await expect.element(text).toHaveValue("Im Zug");
    useSession.setState({
      user: {
        ...user,
        status_text: null,
        status_emoji: null,
        status_until: null,
      },
    });
    await expect.element(text).toHaveValue("");
    await expect
      .element(page.getByRole("button", { name: "Speichern" }))
      .toBeDisabled();
  });

  it("closes the emoji picker on Esc and keeps the menu open", async () => {
    await render(<Sidebar loaded={true} />);
    await profile().click();
    await userEvent.click(page.getByRole("button", { name: "Emoji wählen" }));
    await expect
      .element(page.getByRole("searchbox", { name: "Emoji suchen" }))
      .toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(picker).not.toBeInTheDocument();
    await expect.element(signOut()).toBeVisible();
  });
});
