import { describe, expect, it } from "vitest";

import {
  BIO_MAX,
  PRONOUNS_MAX,
  STATUS_TEXT_MAX,
  cardFormOf,
  fieldMessage,
  isUploadedBanner,
  profileCardPatch,
  profileTextLength,
  safeColor,
  validateBio,
  validateCardForm,
  validateColor,
  validatePronouns,
  validateStatusText,
} from "./rules.ts";
import { animatedAvatarUrl, isUploadedAvatar } from "./avatarUrl.ts";
import { bannerOf } from "../components/profileStyle.ts";
import type { ProfileCard } from "./types.ts";

const ID = "0f8fad5b-d9cb-469f-a165-70867728950e";

describe("profile card rules (mirror of backend/api/src/auth/validate.rs)", () => {
  it("texts: empty clears, limits in characters, control characters", () => {
    expect(validateBio("")).toBeNull();
    expect(validateBio("  Hallo\r\nWelt  ")).toBeNull();
    expect(validateBio("ä".repeat(BIO_MAX))).toBeNull();
    expect(validateBio("x".repeat(BIO_MAX + 1))).toBe("too_long");
    expect(validateBio("a\tb")).toBe("invalid");
    expect(validateBio("a\u0085b")).toBe("invalid");
    for (const bidi of ["\u202a", "\u202e", "\u2066", "\u2069"]) {
      expect(validateStatusText(`a${bidi}b`)).toBe("invalid");
      expect(validatePronouns(`a${bidi}b`)).toBe("invalid");
      expect(validateBio(`a${bidi}b`)).toBe("invalid");
    }
    // Marks, ZWJ emoji and zero-width spaces stay allowed.
    expect(validateStatusText("\u05e9\u200f!")).toBeNull();
    expect(validateStatusText("👩\u200d💻")).toBeNull();
    expect(validateStatusText("a\u200bb")).toBeNull();
    expect(validatePronouns("sie/ihr")).toBeNull();
    expect(validatePronouns("x".repeat(PRONOUNS_MAX + 1))).toBe("too_long");
    expect(validateStatusText("zwei\nZeilen")).toBe("invalid");
    expect(validateStatusText("🦀".repeat(STATUS_TEXT_MAX))).toBeNull();
    expect(validateStatusText("x".repeat(STATUS_TEXT_MAX + 1))).toBe(
      "too_long",
    );
    expect(profileTextLength(" a\r\nb ")).toBe(3);
  });

  it("colors are #rrggbb or unset", () => {
    expect(validateColor("")).toBeNull();
    expect(validateColor("#A1b2C3")).toBeNull();
    for (const raw of ["a1b2c3", "#abc", "#a1b2c3d4", "red", "url(x)"]) {
      expect(validateColor(raw)).toBe("invalid");
    }
    expect(safeColor("#00aa88")).toBe("#00aa88");
    expect(safeColor("red; background: url(x)")).toBeNull();
    expect(safeColor(null)).toBeNull();
  });

  it("uploaded banners are told apart from avatars", () => {
    expect(isUploadedBanner(`/api/banners/${ID}/${ID}`)).toBe(true);
    expect(isUploadedBanner(`/api/avatars/${ID}/${ID}`)).toBe(false);
    expect(isUploadedAvatar(`/api/banners/${ID}/${ID}`)).toBe(false);
    expect(isUploadedBanner("https://cdn.example/banner.png")).toBe(false);
  });

  // GEL-330: the server marks an animated upload by a version-8 UUID as its
  // file name, so its address keeps the shape of every upload.
  it("an animated upload is an upload whose animation has its own address", () => {
    const animated = `/api/avatars/${ID}/0b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d`;
    expect(isUploadedAvatar(animated)).toBe(true);
    expect(animatedAvatarUrl(animated)).toBe(`${animated}/animated`);
    for (const url of [
      `/api/avatars/${ID}/${ID}`,
      `${animated}?animated`,
      `/api/banners/${ID}/0b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d`,
      "https://cdn.example/0b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d",
    ]) {
      expect(animatedAvatarUrl(url)).toBeNull();
    }
  });

  it("the PATCH carries only changed fields, normalised like the API", () => {
    const saved = {
      bio: "Hallo",
      pronouns: "sie/ihr",
      accent_color: "#00aa88",
      avatar_decoration: "ring" as const,
    };
    const now = new Date(2026, 11, 21, 15, 0);
    const form = cardFormOf(saved, now);
    expect(profileCardPatch(form, saved, now)).toEqual({});
    expect(
      profileCardPatch(
        {
          ...form,
          pronouns: " sie/ihr ",
          accent_color: "#00AA88",
          status: { ...form.status, text: " Da " },
          avatar_decoration: "",
        },
        saved,
        now,
      ),
    ).toEqual({
      // The status is sent whole, ending today by default (GEL-111).
      status_text: "Da",
      status_emoji: "",
      status_until: new Date(2026, 11, 22).toISOString(),
      avatar_decoration: "",
    });
    expect(profileCardPatch({ ...form, bio: "" }, saved)).toEqual({ bio: "" });
  });

  // GEL-335
  it("keeps what a newer server set while the rest of the card is saved", () => {
    const saved = {
      avatar_decoration: "crown",
      profile_effect: "fireworks",
      card_frame: "lace",
    } as unknown as ProfileCard;
    const form = { ...cardFormOf(saved), pronouns: "sie/ihr" };
    expect(validateCardForm(form)).toEqual({});
    expect(profileCardPatch(form, saved)).toEqual({ pronouns: "sie/ihr" });
    expect(
      profileCardPatch({ ...form, pronouns: "", card_frame: "" }, saved),
    ).toEqual({ card_frame: "" });
  });

  it("sends the card's tint only when it is switched", () => {
    expect(
      profileCardPatch({ ...cardFormOf({}), card_tinted: true }, {}),
    ).toEqual({ card_tinted: true });
    const tinted = { card_tinted: true };
    expect(profileCardPatch(cardFormOf(tinted), tinted)).toEqual({});
    expect(
      profileCardPatch({ ...cardFormOf(tinted), card_tinted: false }, tinted),
    ).toEqual({ card_tinted: false });
  });

  it("validates the whole card form with German messages", () => {
    const codes = validateCardForm({
      ...cardFormOf({}),
      bio: "x".repeat(BIO_MAX + 1),
      banner_color: "blau",
    });
    expect(codes).toEqual({ bio: "too_long", banner_color: "invalid" });
    expect(fieldMessage("bio", "too_long")).toBe("Über mich: zu lang.");
    expect(fieldMessage("banner_color", "invalid")).toBe(
      "Zum Beispiel #e3a13c.",
    );
    expect(fieldMessage("banner_url", "stale")).toContain(
      "Öffne die Seite neu",
    );
  });
});

describe("banner", () => {
  it("prefers the image, then the banner color, then the accent", () => {
    const image = `/api/banners/${ID}/${ID}`;
    expect(bannerOf({ banner_url: image, banner_color: "#111111" })).toEqual({
      image,
    });
    expect(
      bannerOf({ banner_color: "#111111", accent_color: "#222222" }),
    ).toEqual({ color: "#111111" });
    expect(bannerOf({ accent_color: "#222222" })).toEqual({
      color: "#222222",
    });
    expect(bannerOf({ banner_color: "not-a-color" })).toBeNull();
    // Anything but our own upload path is ignored, like a bad color.
    for (const banner_url of [
      "https://cdn.example/banner.png",
      "/api/banners/../x",
      `/api/avatars/${ID}/${ID}`,
      "javascript:alert(1)",
    ]) {
      expect(bannerOf({ banner_url, banner_color: "#111111" })).toEqual({
        color: "#111111",
      });
    }
    expect(bannerOf({})).toBeNull();
  });
});
