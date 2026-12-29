import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "../api/client.ts";
import { useToasts } from "../components/toasts.ts";
import { setLocale } from "../i18n/locale.ts";
import {
  NOTICE_TEXT_MAX,
  checkNoticeForm,
  noticeFieldMessages,
  noticeForm,
  noticeInput,
  removeNotice,
  type NoticeForm,
} from "./noticeActions.ts";

const remote = vi.hoisted(() => ({ removeNotice: vi.fn() }));
vi.mock("./api.ts", async (original) => ({
  ...(await original<typeof import("./api.ts")>()),
  ...remote,
}));
vi.mock("../components/confirm.ts", () => ({
  confirmAction: async () => true,
}));

const NOW = new Date(2026, 11, 12, 12, 0).getTime();
const form = (overrides: Partial<NoticeForm> = {}): NoticeForm => ({
  kind: "maintenance",
  text_de: "Wartung.",
  text_en: "Maintenance.",
  starts_at: "",
  ends_at: "",
  ...overrides,
});

afterEach(() => setLocale("de", { persist: false }));

describe("the notice form", () => {
  it("starts empty, or from the active notice in local time", () => {
    expect(noticeForm(null)).toEqual(form({ text_de: "", text_en: "" }));
    expect(
      noticeForm({
        id: "n1",
        kind: "outage",
        text_de: "Gestört.",
        text_en: "Down.",
        starts_at: new Date(2026, 11, 14, 22, 5).toISOString(),
        ends_at: null,
        published_at: "2026-12-12T09:00:00Z",
      }),
    ).toEqual({
      kind: "outage",
      text_de: "Gestört.",
      text_en: "Down.",
      starts_at: "2026-12-14T22:05",
      ends_at: "",
    });
  });

  it("sends trimmed texts and times in UTC, or null", () => {
    expect(
      noticeInput(form({ text_de: " A ", starts_at: "2026-12-14T22:00" })),
    ).toEqual({
      kind: "maintenance",
      text_de: "A",
      text_en: "Maintenance.",
      starts_at: new Date(2026, 11, 14, 22, 0).toISOString(),
      ends_at: null,
    });
  });

  it("needs both texts, each at most 500 characters", () => {
    expect(checkNoticeForm(form(), NOW)).toEqual({});
    expect(checkNoticeForm(form({ text_de: "  ", text_en: "" }), NOW)).toEqual({
      text_de: "required",
      text_en: "required",
    });
    // Characters, not UTF-16 units: 500 emoji fit.
    expect(
      checkNoticeForm(form({ text_en: "🛠".repeat(NOTICE_TEXT_MAX) }), NOW),
    ).toEqual({});
    expect(
      checkNoticeForm(form({ text_en: "x".repeat(NOTICE_TEXT_MAX + 1) }), NOW),
    ).toEqual({ text_en: "too_long" });
  });

  it("needs an end in the future and after the start", () => {
    const at = (day: number, hour: number) =>
      `2026-12-${String(day).padStart(2, "0")}T${String(hour).padStart(2, "0")}:00`;
    expect(checkNoticeForm(form({ ends_at: at(12, 11) }), NOW)).toEqual({
      ends_at: "invalid",
    });
    expect(
      checkNoticeForm(
        form({ starts_at: at(14, 22), ends_at: at(14, 21) }),
        NOW,
      ),
    ).toEqual({ ends_at: "invalid" });
    expect(
      checkNoticeForm(
        form({ starts_at: at(14, 22), ends_at: at(14, 23) }),
        NOW,
      ),
    ).toEqual({});
    // A start in the past is fine: the maintenance already runs.
    expect(
      checkNoticeForm(form({ starts_at: at(1, 8), ends_at: at(14, 23) }), NOW),
    ).toEqual({});
  });

  it("says what is wrong with each field", () => {
    expect(
      noticeFieldMessages({
        text_de: "required",
        text_en: "too_long",
        kind: "invalid",
        starts_at: "invalid",
        ends_at: "invalid",
      }),
    ).toEqual({
      text_de: "Bitte einen Text eingeben.",
      text_en: "Höchstens 500 Zeichen.",
      kind: "Bitte Wartung oder Störung wählen.",
      starts_at: "Bitte einen gültigen Beginn wählen.",
      ends_at: "Das Ende muss in der Zukunft und nach dem Beginn liegen.",
    });
    // A control character other than a line break.
    expect(noticeFieldMessages({ text_en: "invalid" })).toEqual({
      text_en: "Nur Text und Zeilenumbrüche, keine Steuerzeichen.",
    });
    setLocale("en", { persist: false });
    expect(noticeFieldMessages({ text_de: "required" })).toEqual({
      text_de: "Please enter a text.",
    });
  });
});

// GEL-808: the toast said "Hinweis nicht entfernt." twice.
it("says why the notice stays when the account is no longer an operator", async () => {
  remote.removeNotice.mockRejectedValueOnce(
    new ApiError("not_found", 404, "not found"),
  );
  expect(await removeNotice(() => {})).toBe(false);
  expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual([
    "Hinweis nicht entfernt. Dein Konto gehört nicht mehr zu den Betreibern.",
  ]);
});
