import { afterEach, beforeEach, expect, it, vi } from "vitest";

const server = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: server.api,
}));

import { ApiError } from "../api/client.ts";
import { releaseUserScope } from "../auth/release.ts";
import {
  changeDisplaySettings,
  loadDisplaySettings,
  resetDisplaySettingsForTests,
  useDisplaySettings,
  type DisplaySettings,
} from "./displaySettings.ts";

const ON: DisplaySettings = {
  autoplay_gifs: true,
  link_previews: true,
  reactions: true,
};

const shown = () => useDisplaySettings.getState();

/** An answer the test gives when it wants to. */
function later() {
  let answer!: (settings: DisplaySettings) => void;
  let refuse!: (error: Error) => void;
  const promise = new Promise<DisplaySettings>((resolve, reject) => {
    answer = resolve;
    refuse = reject;
  });
  return { promise, answer, refuse };
}

beforeEach(() => {
  const items = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => void items.set(key, value),
    removeItem: (key: string) => void items.delete(key),
  });
  server.api.mockReset();
  releaseUserScope("u-a");
});
afterEach(() => {
  resetDisplaySettingsForTests();
  releaseUserScope(null);
  vi.unstubAllGlobals();
});

it("shows everything and offers no switches on a v0.31 server", async () => {
  server.api.mockRejectedValue(new ApiError("not_found", 404, ""));
  await loadDisplaySettings();
  expect(shown()).toEqual({ ...ON, supported: false });
});

it("shows a change at once and sends only that", async () => {
  server.api.mockResolvedValueOnce(ON);
  await loadDisplaySettings();
  const put = later();
  server.api.mockReturnValueOnce(put.promise);
  const saved = changeDisplaySettings({ reactions: false });
  expect(shown().reactions).toBe(false);
  expect(server.api).toHaveBeenLastCalledWith("/me/display-settings", {
    method: "PUT",
    body: { reactions: false },
  });
  // Another device had switched the previews off meanwhile.
  put.answer({ ...ON, reactions: false, link_previews: false });
  expect(await saved).toBe(true);
  expect(shown()).toMatchObject({ reactions: false, link_previews: false });
});

it("goes back to what the server has when a change is not saved", async () => {
  server.api.mockResolvedValueOnce(ON);
  await loadDisplaySettings();
  server.api.mockRejectedValueOnce(new ApiError("internal", 500, ""));
  server.api.mockResolvedValueOnce(ON);
  expect(await changeDisplaySettings({ autoplay_gifs: false })).toBe(false);
  expect(shown().autoplay_gifs).toBe(true);
});

it("lets an answer that comes late not undo a newer choice", async () => {
  const read = later();
  server.api.mockReturnValueOnce(read.promise);
  const loading = loadDisplaySettings();
  server.api.mockResolvedValueOnce({ ...ON, reactions: false });
  await changeDisplaySettings({ reactions: false });
  read.answer(ON);
  await loading;
  expect(shown().reactions).toBe(false);
});

it("keeps each account's last answer for the next visit", async () => {
  server.api.mockResolvedValueOnce({ ...ON, link_previews: false });
  await loadDisplaySettings();
  releaseUserScope("u-b");
  expect(shown()).toEqual({ ...ON, supported: false });
  releaseUserScope("u-a");
  expect(shown()).toMatchObject({ link_previews: false, supported: true });
});
