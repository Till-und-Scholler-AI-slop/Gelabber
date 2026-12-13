import { afterEach, describe, expect, it } from "vitest";

import {
  minorOf,
  reportServerVersion,
  serverDedupesSends,
  useServerVersion,
  versionNotice,
} from "./serverVersion.ts";

afterEach(() => useServerVersion.setState({ server: null }));

describe("server version", () => {
  it("reads major and minor", () => {
    expect(minorOf("0.15.2")).toEqual([0, 15]);
    expect(minorOf("v1.2.0-rc.1")).toEqual([1, 2]);
    expect(minorOf("dev")).toBeNull();
    expect(minorOf("0.x")).toBeNull();
  });

  it("shows nothing for the same version or none to compare", () => {
    expect(versionNotice("0.15.0", "0.15.0")).toBeNull();
    expect(versionNotice("0.15.0", "v0.15.0")).toBeNull();
    // A server from before v0.15 names no version.
    expect(versionNotice("0.15.0", null)).toBeNull();
    expect(versionNotice("0.15.0", "custom")).toBeNull();
  });

  it("offers a reload when the server runs another version", () => {
    expect(versionNotice("0.15.0", "0.15.1")).toBe("reload");
    expect(versionNotice("0.14.1", "0.15.0")).toBe("reload");
    // Either way (GEL-475: "when the server's version differs").
    expect(versionNotice("0.16.0", "0.15.0")).toBe("reload");
  });

  it("calls a tab older than the server's previous minor version unsupported", () => {
    expect(versionNotice("0.13.4", "0.15.0")).toBe("unsupported");
    expect(versionNotice("0.99.0", "1.0.0")).toBe("unsupported");
    expect(versionNotice("0.14.0", "0.15.0")).toBe("reload");
  });

  it("keeps what the server sent, and only that", () => {
    reportServerVersion(undefined);
    reportServerVersion(15);
    reportServerVersion("");
    expect(useServerVersion.getState().server).toBeNull();
    reportServerVersion("0.15.0");
    expect(useServerVersion.getState().server).toBe("0.15.0");
  });

  // GEL-306: only a server that recognises a repeated nonce gets a send
  // whose answer was lost again.
  it.each([
    [null, false],
    ["custom", false],
    ["0.17.4", false],
    ["0.18.0", true],
    ["v0.18.0-rc.1", true],
    ["1.0.0", true],
  ] as const)("server %s dedupes sends: %s", (server, dedupes) => {
    useServerVersion.setState({ server });
    expect(serverDedupesSends()).toBe(dedupes);
  });
});
