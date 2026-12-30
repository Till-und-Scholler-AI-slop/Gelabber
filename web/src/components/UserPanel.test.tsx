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
import { bindDraftAccount, saveDraft } from "../messages/drafts.ts";
import {
  resetPendingMessages,
  saveAttempt,
  type SendAttempt,
} from "../messages/pending.ts";
import { useConfirm } from "./confirm.ts";
import { resetEditDrafts, setEditDraft } from "./editDrafts.ts";
import { logOut, switchTo } from "./logout.tsx";
import { mayReload } from "./reload.ts";
import { UserPanel } from "./UserPanel.tsx";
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

describe("switching accounts (GEL-281)", () => {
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

  it("has the avatar's menu and the gear, and no chevron", () => {
    const markup = html();
    expect(markup).toMatch(
      /<button type="button" class="user-panel-profile" aria-haspopup="menu" aria-expanded="false">/,
    );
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
