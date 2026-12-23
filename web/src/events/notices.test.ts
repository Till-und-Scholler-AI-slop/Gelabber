import {
  afterAll,
  afterEach,
  beforeAll,
  describe,
  expect,
  it,
  vi,
} from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { AccountFrame } from "../ws/protocol.ts";
import { eventNotice, eventNoticePath, eventNoticeText } from "./notices.ts";

beforeAll(() => void vi.stubEnv("TZ", "Europe/Berlin"));
afterAll(() => void vi.unstubAllEnvs());
afterEach(() => setLocale("de", { persist: false }));

const fields = {
  id: "n1",
  k: "started",
  event: "e1",
  server: "s1",
  channel: "v1",
  title: "Spieleabend",
  server_name: "Runde",
  voice: "Sofa",
  starts_at: "2026-12-23T19:00:00.000Z",
  at: "2026-12-23T19:00:02.000Z",
};
const frame = (more: object = {}): AccountFrame => ({
  op: "ev",
  n: { ...fields, ...more },
});
const now = new Date("2026-12-23T12:00:00Z");

describe("the notice of a frame `ev`", () => {
  it("is taken as the server sends it", () => {
    expect(eventNotice(frame())).toEqual({
      id: "n1",
      news: "started",
      event: "e1",
      serverId: "s1",
      channelId: "v1",
      title: "Spieleabend",
      serverName: "Runde",
      voice: "Sofa",
      startsAt: fields.starts_at,
      at: fields.at,
      quiet: false,
    });
    expect(eventNotice(frame({ q: true }))?.quiet).toBe(true);
  });

  it("is none for unknown news, a missing field or another frame", () => {
    expect(eventNotice(frame({ k: "newer" }))).toBeNull();
    for (const field of Object.keys(fields))
      expect(eventNotice(frame({ [field]: undefined })), field).toBeNull();
    expect(eventNotice({ op: "ev", n: null })).toBeNull();
    expect(eventNotice({ op: "sc" })).toBeNull();
  });
});

it.each([
  ["started", "Spieleabend beginnt", "Sofa · Runde", "/s/s1/c/v1"],
  ["moved", "Spieleabend wurde verschoben", "Neue Zeit: Heute, 20:00", "/s/s1"],
  ["cancelled", "Spieleabend wurde abgesagt", "Runde", "/s/s1"],
])("says that it %s and leads there", (k, title, body, path) => {
  const notice = eventNotice(frame({ k }))!;
  expect(eventNoticeText(notice, now)).toEqual({ title, body });
  expect(eventNoticePath(notice)).toBe(path);
});
