import { describe, expect, it, vi } from "vitest";

import { confirmAndLeave, inServer } from "./leave.ts";

const server = { id: "s1", name: "Wohnzimmer" };

function deps(pathname: string, answer: boolean) {
  return {
    confirm: vi.fn(() => Promise.resolve(answer)),
    leave: vi.fn(),
    pathname,
    goHome: vi.fn(),
  };
}

describe("leaving a server from a menu", () => {
  it("knows the pages of a server", () => {
    expect(inServer("/s/s1", "s1")).toBe(true);
    expect(inServer("/s/s1/c/c1", "s1")).toBe(true);
    expect(inServer("/s/s1/settings", "s1")).toBe(true);
    expect(inServer("/s/s10", "s1")).toBe(false);
    expect(inServer("/d/x", "s1")).toBe(false);
  });

  it("asks first and leaves nothing when declined", async () => {
    const d = deps("/s/s1/c/c1", false);
    expect(await confirmAndLeave(server, d)).toBe(false);
    expect(d.confirm).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "Server „Wohnzimmer“ verlassen?",
        confirmLabel: "Verlassen",
      }),
    );
    expect(d.leave).not.toHaveBeenCalled();
    expect(d.goHome).not.toHaveBeenCalled();
  });

  it("leaves the open server and goes home", async () => {
    const d = deps("/s/s1/c/c1", true);
    expect(await confirmAndLeave(server, d)).toBe(true);
    expect(d.leave).toHaveBeenCalledExactlyOnceWith("s1");
    expect(d.goHome).toHaveBeenCalledOnce();
  });

  it("stays on the page when another server is left", async () => {
    const d = deps("/s/s10/c/c1", true);
    expect(await confirmAndLeave(server, d)).toBe(true);
    expect(d.leave).toHaveBeenCalledExactlyOnceWith("s1");
    expect(d.goHome).not.toHaveBeenCalled();
  });
});
