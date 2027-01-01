// GEL-348: what the service worker stores of a share, and who gets it until
// when, in the browser's own IndexedDB.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useSession } from "../auth/store.ts";
import type { User } from "../auth/types.ts";
import { followShare } from "./follow.ts";
import { dropShare, SHARE_FOR_MS, textOf, waitingShare } from "./store.ts";
import { shareToWorker } from "./worker.testing.ts";

const signIn = (id: string | null) =>
  useSession.setState({
    status: id ? "authenticated" : "anonymous",
    user: id ? ({ id, name: id } as User) : null,
  });
const photo = (name: string) =>
  new File(["bytes of " + name], name, { type: "image/png" });

beforeEach(() => shareToWorker({ text: "Hallo", files: [photo("a.png")] }));
afterEach(() => {
  vi.restoreAllMocks();
  useSession.setState({ status: "unknown", user: null });
});

describe("a share on the device", () => {
  it("keeps text, address and files as they were shared", async () => {
    const led = await shareToWorker({
      text: "Schau mal",
      url: "https://example.org/a",
      files: [photo("b.png"), photo("c.png")],
    });
    expect(led).toBe("/share");
    const share = await waitingShare("ada");
    expect(share?.text).toBe("Schau mal\nhttps://example.org/a");
    expect(share?.files.map(({ name, type }) => [name, type])).toEqual([
      ["b.png", "image/png"],
      ["c.png", "image/png"],
    ]);
    // Read after the device forgot it, as an upload does.
    await dropShare(share!);
    expect(await waitingShare("ada")).toBeNull();
    expect(await share!.files[1]!.text()).toBe("bytes of c.png");
  });

  it("goes to whoever signs in next, and to nobody after that", async () => {
    expect((await waitingShare(null))?.text).toBe("Hallo");
    expect((await waitingShare("ada"))?.text).toBe("Hallo");
    expect((await waitingShare("ada"))?.text).toBe("Hallo");
    expect(await waitingShare("bea")).toBeNull();
    expect(await waitingShare("ada")).toBeNull();
  });

  it("is gone after ten minutes", async () => {
    const { at } = (await waitingShare("ada"))!;
    const last = at + SHARE_FOR_MS - 1;
    expect(await waitingShare("ada", null, last)).not.toBeNull();
    expect(await waitingShare("ada", null, last + 1)).toBeNull();
    expect(await waitingShare("ada")).toBeNull();
  });

  it("keeps a newer share when the older one is dropped", async () => {
    const old = (await waitingShare("ada"))!;
    vi.spyOn(Date, "now").mockReturnValue(old.at + 1);
    await shareToWorker({ text: "Neu" });
    await dropShare(old);
    expect((await waitingShare("ada"))?.text).toBe("Neu");
  });

  it("says when the device has no room, and keeps no older share", async () => {
    vi.spyOn(IDBObjectStore.prototype, "put").mockImplementation(() => {
      throw new DOMException("", "QuotaExceededError");
    });
    expect(await shareToWorker({ text: "Neu" })).toBe("/share?failed=true");
    vi.restoreAllMocks();
    expect(await waitingShare("ada")).toBeNull();
  });
});

describe("a share and the session", () => {
  let stop: () => void;
  afterEach(() => stop());

  it("goes with a sign-out, also when no page had seen it", async () => {
    signIn("ada");
    stop = followShare();
    await expect.poll(() => waitingShare(null)).toBeNull();
    // Shared while the app is open.
    await shareToWorker({ text: "Später" });
    signIn(null);
    await expect.poll(() => waitingShare(null)).toBeNull();
  });

  it("goes when another account comes into use", async () => {
    signIn("ada");
    stop = followShare();
    signIn("bea");
    await expect.poll(() => waitingShare("bea")).toBeNull();
  });

  it("waits for a sign-in while signed out", async () => {
    signIn(null);
    stop = followShare();
    expect((await waitingShare(null))?.text).toBe("Hallo");
    signIn("ada");
    await expect.poll(() => waitingShare("bea")).toBeNull();
  });
});

it("puts text and address together, each once", () => {
  const link = "https://example.org/a";
  expect(textOf(" Schau mal\r\nhier ", link)).toBe(`Schau mal\nhier\n${link}`);
  expect(textOf(link, link)).toBe(link);
  expect(textOf(`Artikel (${link}).`, link)).toBe(`Artikel (${link}).`);
  expect(textOf(`${link}/more`, link)).toBe(`${link}/more\n${link}`);
  expect(textOf("", link)).toBe(link);
  expect(textOf("Nur Text", "")).toBe("Nur Text");
});
