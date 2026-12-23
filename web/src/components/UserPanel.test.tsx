import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const fixture = vi.hoisted(() => ({
  voice: { status: "idle" },
  leaveVoice: vi.fn(),
  logout: vi.fn(async () => undefined),
  logoutAll: vi.fn(async () => undefined),
  switchAccount: vi.fn(async () => undefined),
  accounts: undefined as
    { accounts: Record<string, unknown>[]; max: number } | undefined,
  session: {
    user: null as Record<string, unknown> | null,
    operator: false,
  },
  feedback: undefined as { enabled: boolean; unread: number } | undefined,
  overview: undefined as
    { open_reports: number; open_feedback: number } | undefined,
  install: { standalone: false, desktop: null } as {
    standalone: boolean;
    desktop: "windows" | "linux" | null;
  },
}));
vi.mock("../pwa/install.ts", () => ({
  useInstallation: (select: (state: typeof fixture.install) => unknown) =>
    select(fixture.install),
}));
vi.mock("../voice/session.ts", () => ({
  useVoice: Object.assign(
    (select: (state: unknown) => unknown) => select(fixture.voice),
    { getState: () => fixture.voice },
  ),
  leaveVoice: fixture.leaveVoice,
}));
// A server render reads a store's initial state: the session comes from here.
vi.mock("../auth/session.ts", () => ({
  logout: fixture.logout,
  logoutAll: fixture.logoutAll,
  switchAccount: fixture.switchAccount,
  addAccount: vi.fn(),
  useSession: (select: (state: typeof fixture.session) => unknown) =>
    select(fixture.session),
  useProfileWrites: (select: (state: { pending: number }) => unknown) =>
    select({ pending: 0 }),
  claimProfileWrite: () => null,
  updateProfile: vi.fn(),
}));
vi.mock("../auth/accounts.ts", () => ({
  useAccounts: () => ({ data: fixture.accounts }),
  useSeveralAccounts: () => (fixture.accounts?.accounts.length ?? 0) > 1,
}));
vi.mock("@tanstack/react-query", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-query")>()),
  useQueryClient: () => ({ invalidateQueries: () => Promise.resolve() }),
}));
vi.mock("../feedback/queries.ts", () => ({
  useFeedbackStatus: () => ({ data: fixture.feedback }),
}));
vi.mock("../scheduled/queries.ts", () => ({
  useScheduled: () => ({ data: undefined }),
}));
vi.mock("../bookmarks/queries.ts", () => ({
  useMarks: () => ({ data: undefined }),
}));
vi.mock("../operator/queries.ts", () => ({
  useOperatorOverview: () => ({ data: fixture.overview }),
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  // A plain anchor that says where it leads, without the router: where it
  // goes and its own attributes.
  Link: ({
    to,
    params,
    children,
    className,
    title,
    role,
    "aria-label": label,
  }: {
    to: string;
    params?: Record<string, string>;
    children?: ReactNode;
    className?: string;
    title?: string;
    role?: string;
    "aria-label"?: string;
  }) => (
    <a
      href={to.replace(/\$(\w+)/g, (_, name: string) => params?.[name] ?? "")}
      role={role}
      className={className}
      aria-label={label}
      title={title}
    >
      {children}
    </a>
  ),
  useNavigate: () => () => Promise.resolve(),
}));

import { useSession as useAccount } from "../auth/store.ts";
import type { User } from "../auth/types.ts";
import { setLocale } from "../i18n/locale.ts";
import { bindDraftAccount, saveDraft } from "../messages/drafts.ts";
import {
  resetPendingMessages,
  saveAttempt,
  type SendAttempt,
} from "../messages/pending.ts";
import { useConfirm } from "./confirm.ts";
import { resetEditDrafts, setEditDraft } from "./editDrafts.ts";
import { logOut, switchTo } from "./logout.tsx";
import { accountStep } from "./accountKeys.ts";
import { mayReload } from "./reload.ts";
import { AccountMenu, UserPanel } from "./UserPanel.tsx";
import { ownPresence, panelSubtitle, presenceLine } from "./userPresence.ts";

const lena = {
  id: "u1",
  name: "Lena",
  email: "lena@example.test",
  avatar_url: null,
};

describe("logging out", () => {
  beforeEach(() => {
    fixture.voice = { status: "idle" };
    fixture.leaveVoice.mockReset();
    fixture.logout.mockReset();
    useAccount.setState({ user: lena as User });
  });
  afterEach(() => {
    useConfirm.setState({ pending: null });
    resetPendingMessages();
    resetEditDrafts();
    bindDraftAccount(null);
    useAccount.setState({ user: null });
  });

  const asked = async () => {
    const result = logOut();
    const pending = useConfirm.getState().pending;
    if (pending) useConfirm.getState().answer(pending.id, false);
    await expect(result).resolves.toBe(false);
    return pending;
  };
  const queued = (): SendAttempt => ({
    id: "tmp:1",
    channelId: "c1",
    stamp: { userId: lena.id, generation: 0 },
    content: "hallo",
    files: [],
    replyMention: true,
    createdAt: 0,
    status: "queued",
    stage: "bind",
    retry: false,
    uploadedIds: [],
    uploadBreaks: 0,
    controller: new AbortController(),
  });

  it("asks with nothing to lose too", async () => {
    const pending = await asked();
    expect(pending?.title).toBe("Von Gelabber abmelden?");
    expect(pending?.message).toBeUndefined();
    expect(renderToStaticMarkup(pending?.details)).toContain(
      "Auf diesem Gerät nicht mehr fragen",
    );
    expect(fixture.logout).not.toHaveBeenCalled();
  });

  it("names a message that is not sent yet", async () => {
    const unsent = "Noch nicht gesendete Nachrichten gehen verloren.";
    saveAttempt(queued());
    const pending = await asked();
    expect(pending?.message).toBe(unsent);
    // "Nicht mehr fragen" would not apply to this question.
    expect(pending?.details).toBeUndefined();
    resetPendingMessages();

    saveDraft(lena.id, "c1", { text: "  ", files: [] });
    expect((await asked())?.message).toBeUndefined();
    saveDraft(lena.id, "c1", { text: "angefangen", files: [] });
    expect((await asked())?.message).toBe(unsent);
  });

  it("names an open edit and the call along with it", async () => {
    fixture.voice = { status: "joined" };
    setEditDraft("c1", "m1", "geändert");
    expect((await asked())?.message).toBe(
      "Du verlässt dabei den Sprachkanal. Deine offene Bearbeitung geht verloren.",
    );
  });

  it("asks first during a call, and stays on Abbrechen", async () => {
    fixture.voice = { status: "joined" };
    const result = logOut();
    const pending = useConfirm.getState().pending;
    expect(pending?.title).toBe("Von Gelabber abmelden?");
    expect(pending?.message).toBe("Du verlässt dabei den Sprachkanal.");
    expect(pending?.confirmLabel).toBe("Abmelden");
    useConfirm.getState().answer(pending!.id, false);
    await expect(result).resolves.toBe(false);
    expect(fixture.leaveVoice).not.toHaveBeenCalled();
    expect(fixture.logout).not.toHaveBeenCalled();
  });

  it("leaves the call and signs out once confirmed", async () => {
    fixture.voice = { status: "joined" };
    const result = logOut();
    useConfirm.getState().answer(useConfirm.getState().pending!.id, true);
    await expect(result).resolves.toBe(true);
    expect(fixture.leaveVoice).toHaveBeenCalledOnce();
    expect(fixture.logout).toHaveBeenCalledOnce();
  });
});

describe("user panel subtitle", () => {
  it("always says the presence, never 'Dein Profil'", () => {
    const auto = { mode: "auto" as const, until: null };
    expect(panelSubtitle(presenceLine("o", auto), null)).toBe("Online");
    expect(panelSubtitle(presenceLine("i", auto), "")).toBe("Abwesend");
    expect(panelSubtitle(presenceLine("o", auto), "Zocke gerade")).toBe(
      "Online · Zocke gerade",
    );
  });

  // GEL-199: the bar says until when, not only "Nicht stören".
  it("names the end of a mode that has one", () => {
    const now = Date.parse("2026-11-15T15:00:00Z");
    const dnd = { mode: "dnd" as const, until: "2026-11-15T17:30:00Z" };
    expect(presenceLine("d", dnd, now)).toMatch(/^Nicht stören bis \d\d:\d\d$/);
    expect(panelSubtitle(presenceLine("d", dnd, now), "Zocke")).toMatch(
      /^Nicht stören bis \d\d:\d\d · Zocke$/,
    );
    const later = { mode: "dnd" as const, until: "2026-11-18T17:30:00Z" };
    expect(presenceLine("d", later, now)).toMatch(
      /^Nicht stören bis \S+, \d\d:\d\d$/,
    );
    // Until changed, or an end that passed: the presence alone.
    expect(presenceLine("d", { mode: "dnd", until: null }, now)).toBe(
      "Nicht stören",
    );
    const over = { mode: "dnd" as const, until: "2026-11-15T14:00:00Z" };
    expect(presenceLine("o", over, now)).toBe("Online");
  });

  it("takes the presence of the server in view, else of any server", () => {
    const byServer = { a: { me: "i" as const }, b: { me: "o" as const } };
    expect(ownPresence(byServer, "me", "b")).toBe("o");
    expect(ownPresence(byServer, "me", undefined)).toBe("i");
    expect(ownPresence({}, "me", undefined)).toBe("o");
  });
});

/** The account menu's entries (the popover's lower part), as rendered. */
const menuMarkup = (
  feedback = false,
  unread = false,
  waiting = 0,
  schedules = false,
) =>
  renderToStaticMarkup(
    <AccountMenu
      feedback={feedback}
      unread={unread}
      waiting={waiting}
      schedules={schedules}
      onDone={() => undefined}
      onDialog={() => undefined}
    />,
  );
const menuLabels = (markup: string) =>
  [...markup.matchAll(/<(?:a|button)[^>]*role="menuitem"[^>]*>([^<]+)</g)].map(
    ([, label]) => label,
  );

describe("switching accounts (GEL-281)", () => {
  const account = (id: string, name: string, current = false) => ({
    id,
    name,
    username: name.toLowerCase(),
    avatar_url: null,
    avatar_decoration: null,
    accent_color: null,
    current,
    push: current,
  });
  beforeEach(() => {
    fixture.voice = { status: "idle" };
    fixture.leaveVoice.mockReset();
    fixture.switchAccount.mockReset();
    fixture.session = { user: lena, operator: false };
    useAccount.setState({ user: lena as User });
  });
  afterEach(() => {
    useConfirm.setState({ pending: null });
    resetEditDrafts();
    fixture.accounts = undefined;
    fixture.session = { user: null, operator: false };
    useAccount.setState({ user: null });
  });

  it("lists the accounts signed in here, the one in use checked, then Konto hinzufügen", () => {
    fixture.accounts = {
      accounts: [account("u1", "Lena", true), account("u2", "Verein")],
      max: 5,
    };
    const markup = menuMarkup();
    expect(markup).toContain(">Konto wechseln</div>");
    const rows = [
      ...markup.matchAll(
        /role="menuitemradio" aria-checked="(true|false)" class="shell-menu-item account-switch">.*?<span class="shell-menu-label">(.*?)<\/span>/g,
      ),
    ].map(([, checked, label]) => [
      checked,
      label!.replace(/<small>/g, " | ").replace(/<\/small>/g, ""),
    ]);
    expect(rows).toEqual([
      ["true", "Lena | @lena | Benachrichtigungen auf diesem Gerät"],
      ["false", "Verein | @verein"],
    ]);
    expect(markup).toMatch(
      /role="menuitem" class="shell-menu-item"><span class="shell-menu-label">Konto hinzufügen<\/span>/,
    );
    expect(menuLabels(markup)).toEqual([
      "Profil bearbeiten",
      "Tastenkürzel",
      "Hilfe",
      "Abmelden",
      "Von allen Konten abmelden",
    ]);
  });

  it("offers no second sign-out with one account, and no sixth account", () => {
    fixture.accounts = { accounts: [account("u1", "Lena", true)], max: 5 };
    expect(menuLabels(menuMarkup())).not.toContain("Von allen Konten abmelden");

    fixture.accounts = {
      accounts: ["Lena", "A", "B", "C", "D"].map((name, i) =>
        account(`u${i + 1}`, name, i === 0),
      ),
      max: 5,
    };
    expect(menuMarkup()).toMatch(
      /<button type="button" role="menuitem" class="shell-menu-item" disabled="">.*?Konto hinzufügen<small>Höchstens 5 Konten<\/small>/,
    );
  });

  it("switches without a question when nothing would end", async () => {
    await expect(switchTo("u2")).resolves.toBe(true);
    expect(useConfirm.getState().pending).toBeNull();
    expect(fixture.switchAccount).toHaveBeenCalledWith("u2");
  });

  it("asks first during a call, and stays on Abbrechen", async () => {
    fixture.voice = { status: "joined" };
    const result = switchTo("u2");
    const pending = useConfirm.getState().pending;
    expect(pending?.title).toBe("Konto wechseln?");
    expect(pending?.message).toBe("Du verlässt dabei den Sprachkanal.");
    expect(pending?.confirmLabel).toBe("Wechseln");
    useConfirm.getState().answer(pending!.id, false);
    await expect(result).resolves.toBe(false);
    expect(fixture.leaveVoice).not.toHaveBeenCalled();
    expect(fixture.switchAccount).not.toHaveBeenCalled();

    const again = switchTo("u2");
    useConfirm.getState().answer(useConfirm.getState().pending!.id, true);
    await expect(again).resolves.toBe(true);
    expect(fixture.leaveVoice).toHaveBeenCalledOnce();
    expect(fixture.switchAccount).toHaveBeenCalledWith("u2");
  });

  it("keeps an unsent message out of the question: it waits with its account", async () => {
    saveDraft(lena.id, "c1", { text: "angefangen", files: [] });
    await expect(switchTo("u2")).resolves.toBe(true);
    expect(useConfirm.getState().pending).toBeNull();
    bindDraftAccount(null);
  });
});

describe("account menu", () => {
  afterEach(() => {
    fixture.session = { user: null, operator: false };
  });

  it("is a menu of the account's entries, without Einstellungen", () => {
    fixture.session = { user: lena, operator: false };
    const markup = menuMarkup();
    expect(markup).toMatch(/^<div role="menu" aria-label="Benutzermenü"/);
    expect(menuLabels(markup)).toEqual([
      "Profil bearbeiten",
      "Tastenkürzel",
      "Hilfe",
      "Abmelden",
    ]);
    expect(markup).toMatch(/is-danger"[^>]*>Abmelden</);
    // A line under the status card, one before the accounts and one before
    // signing out.
    expect(markup.match(/<hr class="shell-menu-separator"\/>/g)).toHaveLength(
      3,
    );
    expect(markup).toContain('href="/settings/profile"');
  });

  // GEL-206.
  it("opens the help pages in a new tab, in the interface language", () => {
    fixture.session = { user: lena, operator: false };
    expect(menuMarkup()).toContain(
      '<a href="/de/hilfe" target="_blank" rel="noopener" role="menuitem" class="shell-menu-item">Hilfe</a>',
    );
    setLocale("en", { persist: false });
    const english = menuMarkup();
    expect(menuLabels(english)).toEqual([
      "Edit profile",
      "Keyboard shortcuts",
      "Help",
      "Sign out",
    ]);
    expect(english).toContain('href="/en/help"');
    setLocale("de", { persist: false });
  });

  it("offers Betrieb to an operator, before Abmelden", () => {
    fixture.session = { user: lena, operator: true };
    const markup = menuMarkup();
    expect(menuLabels(markup)).toEqual([
      "Profil bearbeiten",
      "Tastenkürzel",
      "Hilfe",
      "Betrieb",
      "Abmelden",
    ]);
    expect(markup).toContain('href="/operator/servers"');
  });

  it("says how much is open in Betrieb, with a dot", () => {
    fixture.session = { user: lena, operator: true };
    expect(menuLabels(menuMarkup(false, false, 3))).toEqual([
      "Profil bearbeiten",
      "Tastenkürzel",
      "Hilfe",
      "Betrieb (3 offen)",
      "Abmelden",
    ]);
    expect(menuMarkup(false, false, 3)).toContain(
      'Betrieb (3 offen)<span class="unread-dot" aria-hidden="true"></span></a>',
    );
    expect(menuMarkup()).not.toContain("unread-dot");
    setLocale("en", { persist: false });
    expect(menuLabels(menuMarkup(false, false, 3))).toContain(
      "Operations (3 open)",
    );
    setLocale("de", { persist: false });
  });

  it("puts Feedback geben after the profile while feedback is on", () => {
    fixture.session = { user: lena, operator: true };
    expect(menuLabels(menuMarkup(true))).toEqual([
      "Profil bearbeiten",
      "Feedback geben",
      "Tastenkürzel",
      "Hilfe",
      "Betrieb",
      "Abmelden",
    ]);
    expect(menuMarkup(true)).not.toContain("unread-dot");
    expect(menuMarkup(true, true)).toContain(
      'Feedback geben<span class="sr-only">, neue Antwort auf dein Feedback</span><span class="unread-dot" aria-hidden="true"></span></button>',
    );
  });

  it("leads to the scheduled messages where the server has them (GEL-96)", () => {
    fixture.session = { user: lena, operator: false };
    expect(menuLabels(menuMarkup(true, false, 0, true))).toEqual([
      "Profil bearbeiten",
      "Geplante Nachrichten",
      "Feedback geben",
      "Tastenkürzel",
      "Hilfe",
      "Abmelden",
    ]);
  });

  it("opens Settings › App for the desktop app on Windows and Linux (GEL-274)", () => {
    fixture.session = { user: lena, operator: true };
    fixture.install = { standalone: false, desktop: "linux" };
    const markup = menuMarkup(true);
    expect(menuLabels(markup)).toEqual([
      "Profil bearbeiten",
      "Feedback geben",
      "Tastenkürzel",
      "Hilfe",
      "Desktop-App",
      "Betrieb",
      "Abmelden",
    ]);
    expect(markup).toContain(
      '<a href="/settings/app" role="menuitem" class="shell-menu-item">Desktop-App</a>',
    );
    fixture.install = { standalone: false, desktop: null };
    expect(menuLabels(menuMarkup(true))).not.toContain("Desktop-App");
  });

  it("starts with the presence modes, the current one checked (#590)", () => {
    fixture.session = { user: lena, operator: false };
    // A server render reads the store's first state: automatic.
    const markup = menuMarkup();
    const radios = [
      ...markup.matchAll(
        /role="menuitemradio" aria-checked="(true|false)"[^>]*data-presence-mode="(\w+)"/g,
      ),
    ].map(([, checked, mode]) => [mode, checked]);
    expect(radios).toEqual([
      ["auto", "true"],
      ["idle", "false"],
      ["dnd", "false"],
      ["invisible", "false"],
    ]);
    // Away and the others ask for how long first; automatic does not.
    expect(markup.match(/aria-expanded="false"/g)).toHaveLength(3);
    expect(markup).toContain('<span class="presence-mode__dot gel-presence-d"');
    // The modes come before the account's entries.
    expect(markup.indexOf("Nicht stören")).toBeLessThan(
      markup.indexOf("Profil bearbeiten"),
    );
  });

  it("moves with the arrows, round the ends, and up into the status field", () => {
    expect(accountStep("ArrowDown", 0, 3)).toBe(1);
    expect(accountStep("ArrowDown", 2, 3)).toBe(0);
    expect(accountStep("ArrowUp", 2, 3)).toBe(1);
    // -1: the status field above the menu.
    expect(accountStep("ArrowUp", 0, 3)).toBe(-1);
    expect(accountStep("Home", 2, 3)).toBe(0);
    expect(accountStep("End", 0, 3)).toBe(2);
    expect(accountStep("Enter", 0, 3)).toBeNull();
    expect(accountStep("ArrowLeft", 0, 3)).toBeNull();
  });
});

describe("user panel", () => {
  beforeEach(() => {
    fixture.session = { user: lena, operator: false };
  });
  afterEach(() => {
    fixture.voice = { status: "idle" };
    fixture.session = { user: null, operator: false };
    fixture.feedback = undefined;
  });
  const html = () => renderToStaticMarkup(<UserPanel />);

  it("has the avatar's popover and the gear, and no chevron", () => {
    const markup = html();
    expect(markup).not.toContain("<details");
    expect(markup).not.toContain("<summary");
    expect(markup).toMatch(
      /<button type="button" class="user-panel-profile" aria-haspopup="dialog" aria-expanded="false">/,
    );
  });

  it("opens Settings from the gear, in a call too", () => {
    for (const status of ["idle", "joined"]) {
      fixture.voice = { status };
      const markup = html();
      expect(markup).toMatch(
        /<a href="\/settings\/appearance" class="shell-icon-button" aria-label="Einstellungen"/,
      );
      expect(markup).not.toContain("Anrufeinstellungen");
    }
  });

  it("carries an unread reply's dot on the avatar, and says so", () => {
    fixture.feedback = { enabled: true, unread: 2 };
    const markup = html();
    expect(markup).toMatch(
      /<span class="user-panel-avatar" aria-hidden="true">[^]*?<span class="unread-dot" aria-hidden="true"><\/span><\/span>/,
    );
    // Inside the avatar's button, so its name ("Lena Online, neue Antwort
    // …") ends with it; the avatar's presence label stays out of the name.
    const button = markup.slice(0, markup.indexOf("</button>"));
    expect(button).toContain(
      '<span class="sr-only">, neue Antwort auf dein Feedback</span>',
    );
  });

  it("has no dot while every reply is read or feedback is off", () => {
    for (const status of [
      undefined,
      { enabled: false, unread: 3 },
      { enabled: true, unread: 0 },
    ]) {
      fixture.feedback = status;
      expect(html()).not.toContain("unread-dot");
      expect(html()).not.toContain("neue Antwort");
    }
  });
});

describe("user panel of an operator", () => {
  afterEach(() => {
    fixture.session = { user: null, operator: false };
    fixture.overview = undefined;
  });
  const html = () => renderToStaticMarkup(<UserPanel />);
  const avatarDot =
    /<span class="user-panel-avatar" aria-hidden="true">[^]*?<span class="unread-dot" aria-hidden="true"><\/span><\/span>/;

  it("carries a dot on the avatar while reports or feedback are open, and says how many", () => {
    fixture.session = { user: lena, operator: true };
    fixture.overview = { open_reports: 2, open_feedback: 1 };
    const markup = html();
    expect(markup).toMatch(avatarDot);
    const button = markup.slice(0, markup.indexOf("</button>"));
    expect(button).toContain(
      '<span class="sr-only">, 3 offene Einträge im Betrieb</span>',
    );
  });

  it("has no dot with nothing open, nor for anyone but an operator", () => {
    for (const [operator, overview] of [
      [true, { open_reports: 0, open_feedback: 0 }],
      [true, undefined],
      [false, { open_reports: 2, open_feedback: 1 }],
    ] as const) {
      fixture.session = { user: lena, operator };
      fixture.overview = overview;
      expect(html()).not.toContain("unread-dot");
      expect(html()).not.toContain("im Betrieb");
    }
  });
});

// The installed app has no browser menu: "Neu laden" is in the account menu
// (GEL-283), and a reload ends a call.
describe("reloading the installed app", () => {
  beforeEach(() => {
    fixture.voice = { status: "idle" };
  });
  afterEach(() => {
    useConfirm.setState({ pending: null });
    fixture.install = { standalone: false, desktop: null };
    fixture.session = { user: null, operator: false };
  });

  it("offers Neu laden only in the installed app, before Abmelden", () => {
    fixture.session = { user: lena, operator: false };
    expect(menuLabels(menuMarkup())).toEqual([
      "Profil bearbeiten",
      "Tastenkürzel",
      "Hilfe",
      "Abmelden",
    ]);
    fixture.install = { standalone: true, desktop: null };
    expect(menuLabels(menuMarkup())).toEqual([
      "Profil bearbeiten",
      "Tastenkürzel",
      "Hilfe",
      "Neu laden",
      "Abmelden",
    ]);
  });

  it("reloads at once outside a call", async () => {
    await expect(mayReload()).resolves.toBe(true);
    expect(useConfirm.getState().pending).toBeNull();
  });

  it("asks first during a call", async () => {
    fixture.voice = { status: "joined" };
    const result = mayReload();
    const pending = useConfirm.getState().pending;
    expect(pending?.title).toBe("Während des Anrufs neu laden?");
    expect(pending?.confirmLabel).toBe("Neu laden");
    useConfirm.getState().answer(pending!.id, false);
    await expect(result).resolves.toBe(false);
  });
});
