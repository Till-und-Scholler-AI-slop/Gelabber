import { beforeEach, afterEach, describe, expect, it, vi } from "vitest";
import { api, ApiError } from "../api/client.ts";
import {
  bindThemeAccount,
  changeTheme,
  followThemes,
  retryThemes,
  syncThemes,
  themesAnnounced,
  useAccountThemes,
} from "./account.ts";
import { importTheme, type ThemeDocument } from "./model.ts";
import { builtinTheme } from "./presets.ts";
vi.mock("../api/client.ts", () => ({
  api: vi.fn(),
  ApiError: class extends Error {
    constructor(
      _code: string,
      public status: number,
      message: string,
    ) {
      super(message);
    }
  },
}));
const call = vi.mocked(api);
const doc = (active = "dark", revision = 1): ThemeDocument => ({
  version: 2,
  revision,
  active,
  system: { light: "light", dark: "dark" },
  useServerAccents: true,
  customThemes: [],
});
function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}
beforeEach(() => {
  bindThemeAccount(null);
  call.mockReset();
  const data = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => data.set(key, value),
    removeItem: (key: string) => data.delete(key),
  });
});
afterEach(() => {
  bindThemeAccount(null);
  vi.unstubAllGlobals();
});
describe("account theme sync", () => {
  it("migrates a legacy mode only into an uninitialised account", async () => {
    localStorage.setItem("gelabber.theme", "light");
    bindThemeAccount("a");
    call
      .mockResolvedValueOnce(doc("dark", 0))
      .mockResolvedValueOnce(doc("light", 1));
    await syncThemes();
    expect(call).toHaveBeenLastCalledWith("/me/themes/v2", {
      method: "PUT",
      body: doc("light", 0),
    });
    expect(useAccountThemes.getState().doc.active).toBe("light");
  });
  it("ignores late responses from the previous account, including a save", async () => {
    bindThemeAccount("a");
    call.mockResolvedValueOnce(doc());
    await syncThemes();
    const pending = deferred<ThemeDocument>();
    call.mockReturnValueOnce(pending.promise);
    const save = changeTheme({ kind: "apply", id: "nord" });
    bindThemeAccount("b");
    call.mockResolvedValueOnce(doc("gruvbox"));
    await syncThemes();
    pending.resolve(doc("nord", 2));
    await save;
    expect(useAccountThemes.getState()).toMatchObject({
      owner: "b",
      doc: { active: "gruvbox" },
      pending: null,
    });
  });
  it("keeps offline changes across reloads and rebases retry without losing other themes", async () => {
    bindThemeAccount("a");
    call.mockResolvedValueOnce(doc());
    await syncThemes();
    call.mockRejectedValueOnce(new Error("offline"));
    await changeTheme({ kind: "apply", id: "nord" });
    bindThemeAccount(null);
    bindThemeAccount("a");
    expect(useAccountThemes.getState()).toMatchObject({
      pending: { kind: "apply", id: "nord" },
      status: "error",
    });
    const theme = importTheme(JSON.stringify(builtinTheme("nord")));
    const remote = { ...doc("gruvbox", 4), customThemes: [theme] };
    call
      .mockResolvedValueOnce(remote)
      .mockResolvedValueOnce({ ...remote, active: "nord", revision: 5 });
    await retryThemes();
    expect(call).toHaveBeenLastCalledWith("/me/themes/v2", {
      method: "PUT",
      body: { ...remote, active: "nord" },
    });
    expect(useAccountThemes.getState()).toMatchObject({
      pending: null,
      doc: { revision: 5, customThemes: [theme] },
    });
  });
  it("retains the draft operation on revision conflict and blocks destructive replacement", async () => {
    bindThemeAccount("a");
    call.mockResolvedValueOnce(doc());
    await syncThemes();
    call.mockRejectedValueOnce(new ApiError("theme_conflict", 409, "conflict"));
    await changeTheme({ kind: "apply", id: "nord" });
    expect(useAccountThemes.getState().status).toBe("conflict");
    expect(await changeTheme({ kind: "apply", id: "light" })).toBe(false);
    expect(useAccountThemes.getState().pending).toEqual({
      kind: "apply",
      id: "nord",
    });
  });
  it("deletes an active custom theme and falls back to dark", async () => {
    const theme = importTheme(JSON.stringify(builtinTheme("dark")));
    bindThemeAccount("a");
    call.mockResolvedValueOnce({ ...doc(theme.id), customThemes: [theme] });
    await syncThemes();
    call.mockResolvedValueOnce(doc("dark", 2));
    await changeTheme({ kind: "delete", id: theme.id });
    expect(call).toHaveBeenLastCalledWith("/me/themes/v2", {
      method: "PUT",
      body: doc("dark", 1),
    });
  });
  it("switches server accents off for the account, and nothing else", async () => {
    bindThemeAccount("u1");
    call.mockResolvedValueOnce(doc("nord"));
    await syncThemes();
    const off = { ...doc("nord"), useServerAccents: false };
    call.mockResolvedValueOnce({ ...off, revision: 2 });
    await changeTheme({ kind: "serverAccents", on: false });
    expect(call).toHaveBeenLastCalledWith("/me/themes/v2", {
      method: "PUT",
      body: off,
    });
    expect(useAccountThemes.getState().doc.useServerAccents).toBe(false);
  });
  it("falls back to the default pair when a theme of System is deleted", async () => {
    const theme = importTheme(JSON.stringify(builtinTheme("nord")));
    const system = { light: "rose-pine", dark: theme.id };
    bindThemeAccount("a");
    call.mockResolvedValueOnce({
      ...doc("system"),
      system,
      customThemes: [theme],
    });
    await syncThemes();
    const saved = { light: "rose-pine", dark: "dark" };
    call.mockResolvedValueOnce({ ...doc("system", 2), system: saved });
    await changeTheme({ kind: "delete", id: theme.id });
    expect(call).toHaveBeenLastCalledWith("/me/themes/v2", {
      method: "PUT",
      body: { ...doc("system"), system: saved },
    });
  });
  it("stores a theme without applying it while the device has its own", async () => {
    const theme = importTheme(JSON.stringify(builtinTheme("nord")));
    bindThemeAccount("a");
    call.mockResolvedValueOnce(doc("light"));
    await syncThemes();
    const saved = { ...doc("light", 2), customThemes: [theme] };
    call.mockResolvedValueOnce(saved);
    await changeTheme({ kind: "save", theme, keepActive: true });
    expect(call).toHaveBeenLastCalledWith("/me/themes/v2", {
      method: "PUT",
      body: { ...saved, revision: 1 },
    });
  });
  it("reads a change that another device announces, and not its own", async () => {
    bindThemeAccount("a");
    call.mockResolvedValueOnce(doc());
    await syncThemes();
    call.mockResolvedValueOnce(doc("nord", 2));
    await themesAnnounced(2);
    expect(useAccountThemes.getState().doc.active).toBe("nord");
    call.mockClear();
    await themesAnnounced(2);
    expect(call).not.toHaveBeenCalled();
  });
  it("does not lose an announcement that arrives during a save", async () => {
    bindThemeAccount("a");
    call.mockResolvedValueOnce(doc());
    await syncThemes();
    const pending = deferred<ThemeDocument>();
    call.mockReturnValueOnce(pending.promise);
    const save = changeTheme({ kind: "apply", id: "nord" });
    await themesAnnounced(2);
    await themesAnnounced(3);
    call.mockClear();
    call.mockResolvedValueOnce(doc("gruvbox", 3));
    pending.resolve(doc("nord", 2));
    await save;
    expect(call).toHaveBeenCalledTimes(1);
    expect(useAccountThemes.getState().doc).toEqual(doc("gruvbox", 3));
  });
  it.each(["ready", "resync"] as const)(
    "shows a change missed while the socket was down after a %s",
    async (event) => {
      const on: Partial<Record<"ready" | "resync", () => void>> = {};
      const stop = followThemes({
        onAccount: () => () => {},
        onReady: (listener) => ((on.ready = listener), () => {}),
        onResync: (listener) => ((on.resync = listener), () => {}),
      });
      bindThemeAccount("a");
      call.mockResolvedValueOnce(doc());
      await syncThemes();
      call.mockResolvedValueOnce(doc("nord", 2));
      on[event]?.();
      await vi.waitFor(() =>
        expect(useAccountThemes.getState().doc).toEqual(doc("nord", 2)),
      );
      stop();
    },
  );
  it("adopts the account another tab initialised first", async () => {
    localStorage.setItem("gelabber.theme", "light");
    bindThemeAccount("a");
    call
      .mockResolvedValueOnce(doc("dark", 0))
      .mockRejectedValueOnce(new ApiError("theme_conflict", 409, "conflict"))
      .mockResolvedValueOnce(doc("nord", 1));
    await syncThemes();
    expect(call).toHaveBeenCalledTimes(3);
    expect(useAccountThemes.getState()).toMatchObject({
      doc: { active: "nord", revision: 1 },
      pending: null,
      status: "ready",
    });
  });
  it("sends a change restored from the cache on the next sync", async () => {
    bindThemeAccount("a");
    call.mockResolvedValueOnce(doc());
    await syncThemes();
    call.mockRejectedValueOnce(new Error("offline"));
    await changeTheme({ kind: "apply", id: "nord" });
    bindThemeAccount(null);
    bindThemeAccount("a");
    call
      .mockResolvedValueOnce(doc("gruvbox", 4))
      .mockResolvedValueOnce(doc("nord", 5));
    await syncThemes();
    expect(call).toHaveBeenLastCalledWith("/me/themes/v2", {
      method: "PUT",
      body: doc("nord", 4),
    });
    expect(useAccountThemes.getState()).toMatchObject({
      pending: null,
      status: "ready",
      doc: { revision: 5 },
    });
  });
  it("retries an unsynced change when the tab comes back", async () => {
    bindThemeAccount("a");
    call.mockResolvedValueOnce(doc());
    await syncThemes();
    call.mockRejectedValueOnce(new Error("offline"));
    await changeTheme({ kind: "apply", id: "nord" });
    expect(useAccountThemes.getState().status).toBe("error");
    call
      .mockResolvedValueOnce(doc("dark", 1))
      .mockResolvedValueOnce(doc("nord", 2));
    await syncThemes();
    expect(useAccountThemes.getState()).toMatchObject({
      pending: null,
      status: "ready",
    });
  });
  it("leaves a conflict to the user", async () => {
    bindThemeAccount("a");
    call.mockResolvedValueOnce(doc());
    await syncThemes();
    call.mockRejectedValueOnce(new ApiError("theme_conflict", 409, "conflict"));
    await changeTheme({ kind: "apply", id: "nord" });
    call.mockClear();
    await syncThemes();
    expect(call).not.toHaveBeenCalled();
    expect(useAccountThemes.getState().status).toBe("conflict");
  });
  it("does not take over another tab's change while it is being sent", async () => {
    bindThemeAccount("a");
    call.mockResolvedValueOnce(doc());
    await syncThemes();
    const pending = deferred<ThemeDocument>();
    call.mockReturnValueOnce(pending.promise);
    const save = changeTheme({ kind: "apply", id: "nord" });
    // A second tab binds the same account from the shared cache meanwhile.
    const cached = localStorage.getItem("gelabber.themes.v1:a");
    bindThemeAccount(null);
    localStorage.setItem("gelabber.themes.v1:a", cached!);
    bindThemeAccount("a");
    expect(useAccountThemes.getState()).toMatchObject({
      pending: null,
      status: "loading",
    });
    pending.resolve(doc("nord", 2));
    await save;
  });
  it("takes over a change whose sending tab went away mid-save", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    try {
      bindThemeAccount("a");
      call.mockResolvedValueOnce(doc());
      await syncThemes();
      const pending = deferred<ThemeDocument>();
      call.mockReturnValueOnce(pending.promise);
      void changeTheme({ kind: "apply", id: "nord" });
      // The sending tab closed: its marker stays in the cache.
      const cached = localStorage.getItem("gelabber.themes.v1:a");
      bindThemeAccount(null);
      localStorage.setItem("gelabber.themes.v1:a", cached!);
      vi.advanceTimersByTime(31_000);
      bindThemeAccount("a");
      expect(useAccountThemes.getState()).toMatchObject({
        pending: { kind: "apply", id: "nord" },
        status: "error",
      });
    } finally {
      vi.useRealTimers();
    }
  });
  it("discards corrupt cache and never overwrites an existing account during migration", async () => {
    localStorage.setItem("gelabber.themes.v1:a", "{broken");
    localStorage.setItem("gelabber.theme", "light");
    bindThemeAccount("a");
    call.mockResolvedValueOnce(doc("nord", 12));
    await syncThemes();
    expect(call).toHaveBeenCalledTimes(1);
    expect(useAccountThemes.getState().doc.active).toBe("nord");
  });
});
