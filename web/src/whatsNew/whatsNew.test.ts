import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  entriesUpTo,
  takeWhatsNewNotice,
  unseenEntries,
  type WhatsNewEntry,
} from "./whatsNew.ts";

const entry = (version: string): WhatsNewEntry => ({
  version,
  de: `Neu in ${version}.`,
  en: `New in ${version}.`,
});
const NOTES = ["0.19.0", "0.18.0", "0.10.0", "0.9.0"].map(entry);
const KEY = "gelabber.whatsNew";
const versions = (entries: WhatsNewEntry[]) => entries.map((e) => e.version);

describe("unseen entries", () => {
  it("are those after the last seen version up to the running one, newest first", () => {
    expect(versions(unseenEntries(NOTES, "0.9.0", "0.18.0"))).toEqual([
      "0.18.0",
      "0.10.0",
    ]);
  });

  it("are none on a first run, the same version or a downgrade", () => {
    expect(unseenEntries(NOTES, null, "0.19.0")).toEqual([]);
    expect(unseenEntries(NOTES, "0.18.0", "0.18.0")).toEqual([]);
    expect(unseenEntries(NOTES, "0.19.0", "0.18.0")).toEqual([]);
  });

  it("compare versions by number, not by text", () => {
    expect(versions(entriesUpTo(NOTES, "0.9.5"))).toEqual(["0.9.0"]);
    expect(versions(unseenEntries(NOTES, "0.9.0", "0.10.0"))).toEqual([
      "0.10.0",
    ]);
  });
});

describe("the notice after an update", () => {
  let stored: Map<string, string>;
  beforeEach(() => {
    stored = new Map();
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => stored.get(key) ?? null,
      setItem: (key: string, value: string) => void stored.set(key, value),
    });
  });
  afterEach(() => vi.unstubAllGlobals());

  it("says nothing on a fresh install, and starts counting from there", () => {
    expect(takeWhatsNewNotice("0.18.0", NOTES)).toBeNull();
    expect(stored.get(KEY)).toBe("0.18.0");
    expect(takeWhatsNewNotice("0.19.0", NOTES)?.version).toBe("0.19.0");
  });

  it("comes once per version", () => {
    stored.set(KEY, "0.10.0");
    expect(takeWhatsNewNotice("0.18.0", NOTES)).toEqual(entry("0.18.0"));
    expect(stored.get(KEY)).toBe("0.18.0");
    expect(takeWhatsNewNotice("0.18.0", NOTES)).toBeNull();
  });

  it("does not come for a version without notes", () => {
    stored.set(KEY, "0.18.0");
    expect(takeWhatsNewNotice("0.18.1", NOTES)).toBeNull();
    expect(stored.get(KEY)).toBe("0.18.1");
  });

  it("names the newest unseen version after several updates at once", () => {
    stored.set(KEY, "0.9.0");
    expect(takeWhatsNewNotice("0.19.2", NOTES)?.version).toBe("0.19.0");
    stored.set(KEY, "0.9.0");
    // Notes ahead of the running version are not yet its own.
    expect(takeWhatsNewNotice("0.18.0", NOTES)?.version).toBe("0.18.0");
  });

  it("says nothing after a downgrade, nor again on the way back up", () => {
    stored.set(KEY, "0.19.0");
    expect(takeWhatsNewNotice("0.18.0", NOTES)).toBeNull();
    expect(stored.get(KEY)).toBe("0.19.0");
    expect(takeWhatsNewNotice("0.19.0", NOTES)).toBeNull();
  });

  it("treats a stored value it cannot read as a first run", () => {
    stored.set(KEY, "neu");
    expect(takeWhatsNewNotice("0.19.0", NOTES)).toBeNull();
    expect(stored.get(KEY)).toBe("0.19.0");
  });

  it("stays quiet where the browser keeps nothing", () => {
    vi.stubGlobal("localStorage", {
      getItem: () => {
        throw new DOMException("blocked", "SecurityError");
      },
    });
    expect(takeWhatsNewNotice("0.19.0", NOTES)).toBeNull();
    vi.stubGlobal("localStorage", {
      getItem: () => "0.9.0",
      setItem: () => {
        throw new DOMException("full", "QuotaExceededError");
      },
    });
    expect(takeWhatsNewNotice("0.19.0", NOTES)).toBeNull();
  });
});
