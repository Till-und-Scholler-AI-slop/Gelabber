import { afterEach, describe, expect, it, vi } from "vitest";

import { resetMalformedReports } from "../api/wire.ts";
import { setLocale } from "../i18n/locale.ts";
import {
  CLOSED_NOTICE_KEY,
  closeNotice,
  closedNotice,
  getNotice,
  noticeText,
  noticeTitle,
  parseNotice,
  type Notice,
} from "./notice.ts";

const HOUR = 3_600_000;

/** An instant given in this machine's time zone, as the API sends it. */
const local = (day: number, hour: number, minute = 0) =>
  new Date(2026, 11, day, hour, minute).toISOString();

const notice = (overrides: Partial<Notice> = {}): Notice => ({
  id: "n1",
  kind: "maintenance",
  text_de: "Kurz nicht erreichbar.",
  text_en: "Briefly unavailable.",
  starts_at: null,
  ends_at: null,
  published_at: "2026-12-12T09:00:00Z",
  ...overrides,
});

function answer(status: number, body: unknown) {
  const fetch = vi.fn(async () =>
    status === 204
      ? new Response(null, { status })
      : new Response(JSON.stringify(body), {
          status,
          headers: { "Content-Type": "application/json" },
        }),
  );
  vi.stubGlobal("fetch", fetch);
  return fetch;
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  resetMalformedReports();
  setLocale("de", { persist: false });
});

describe("the notice's text", () => {
  it("is the one in the viewer's language", () => {
    expect(noticeText(notice(), "de")).toBe("Kurz nicht erreichbar.");
    expect(noticeText(notice(), "en")).toBe("Briefly unavailable.");
  });
});

describe("the notice's title", () => {
  it("names the kind when no maintenance is scheduled", () => {
    expect(noticeTitle(notice())).toBe("Wartung");
    // An outage with a start is still an outage.
    expect(
      noticeTitle(notice({ kind: "outage", starts_at: local(14, 22) })),
    ).toBe("Störung");
    setLocale("en", { persist: false });
    expect(noticeTitle(notice({ kind: "outage" }))).toBe("Outage");
  });

  it("says when a maintenance runs, in local time", () => {
    const sameDay = notice({
      starts_at: local(14, 22),
      ends_at: local(14, 23, 30),
    });
    expect(noticeTitle(sameDay)).toBe(
      "Geplante Wartung am 14. Dezember 2026 von 22:00 bis 23:30",
    );
    const open = notice({ starts_at: local(14, 22) });
    expect(noticeTitle(open)).toBe(
      "Geplante Wartung am 14. Dezember 2026 ab 22:00",
    );
    const span = notice({ starts_at: local(14, 22), ends_at: local(15, 2) });
    expect(noticeTitle(span)).toBe(
      "Geplante Wartung vom 14.12.2026, 22:00 bis 15.12.2026, 02:00",
    );
    setLocale("en", { persist: false });
    expect(noticeTitle(sameDay)).toBe(
      "Scheduled maintenance on 14 December 2026 from 22:00 to 23:30",
    );
    expect(noticeTitle(open)).toBe(
      "Scheduled maintenance on 14 December 2026 from 22:00",
    );
    expect(noticeTitle(span)).toBe(
      "Scheduled maintenance from 14 Dec 2026, 22:00 to 15 Dec 2026, 02:00",
    );
  });
});

describe("parseNotice", () => {
  it("takes the notice as the API sends it", () => {
    expect(parseNotice(notice())).toEqual(notice());
  });

  it("drops a shape it cannot show", () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    expect(parseNotice({ ...notice(), kind: "party" })).toBeNull();
    expect(parseNotice({ ...notice(), text_en: "" })).toBeNull();
    expect(parseNotice({ ...notice(), ends_at: "soon" })).toBeNull();
    expect(parseNotice({ ...notice(), id: 7 })).toBeNull();
    expect(parseNotice("notice")).toBeNull();
  });
});

describe("getNotice", () => {
  it("reads GET /api/notice", async () => {
    const fetch = answer(200, { notice: notice() });
    await expect(getNotice()).resolves.toEqual(notice());
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("/api/notice");
    expect(init.method ?? "GET").toBe("GET");
  });

  it("is no notice when there is none, or the server is older (404)", async () => {
    answer(200, { notice: null });
    await expect(getNotice()).resolves.toBeNull();
    answer(404, { error: "not_found", message: "Not found" });
    await expect(getNotice()).resolves.toBeNull();
  });

  it("is no notice once its end has passed on this clock", async () => {
    answer(200, {
      notice: notice({ ends_at: new Date(Date.now() - HOUR).toISOString() }),
    });
    await expect(getNotice()).resolves.toBeNull();
  });

  it("fails on any other error, so the query can retry", async () => {
    answer(500, { error: "internal", message: "Boom" });
    await expect(getNotice()).rejects.toThrow();
  });
});

describe("the closed notice", () => {
  it("is remembered by id in this browser", () => {
    const store = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => store.get(key) ?? null,
      setItem: (key: string, value: string) => store.set(key, value),
    });
    expect(closedNotice()).toBeNull();
    closeNotice("n1");
    expect(store.get(CLOSED_NOTICE_KEY)).toBe("n1");
    expect(closedNotice()).toBe("n1");
  });

  it("never throws without storage", () => {
    vi.stubGlobal("localStorage", {
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("denied");
      },
    });
    expect(closedNotice()).toBeNull();
    expect(() => closeNotice("n1")).not.toThrow();
  });
});
