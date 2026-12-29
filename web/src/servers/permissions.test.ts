import { describe, expect, it } from "vitest";

import { translate } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import {
  ALL_PERMISSIONS,
  MEMBER_PERMISSIONS,
  PERMISSIONS,
  can,
  effectiveSet,
  normalisePermissions,
} from "./permissions.ts";

describe("permissions", () => {
  it("owner can do everything regardless of the member mask", () => {
    expect(can({ role: "owner", permissions: [] }, "manage_server")).toBe(true);
  });

  it("member is bound to the effective flags", () => {
    const member = {
      role: "member" as const,
      permissions: ["send_messages" as const],
    };
    expect(can(member, "send_messages")).toBe(true);
    expect(can(member, "manage_channels")).toBe(false);
    expect(can(undefined, "send_messages")).toBe(false);
  });

  it("normalises to the API's canonical order without duplicates", () => {
    expect(
      normalisePermissions(["go_live", "send_messages", "go_live"]),
    ).toEqual(["send_messages", "go_live"]);
    expect(normalisePermissions(ALL_PERMISSIONS)).toEqual(ALL_PERMISSIONS);
  });

  it("holds the nineteen flags in the Rust order, administrator first", () => {
    expect(ALL_PERMISSIONS).toEqual([
      "administrator",
      "view_channels",
      "manage_server",
      "moderate_members",
      "create_invites",
      "manage_channels",
      "manage_messages",
      "pin_messages",
      "mention_everyone",
      "send_messages",
      "send_files",
      "add_reactions",
      "embed_links",
      "read_history",
      "join_voice",
      "speak",
      "camera",
      "voice_activity",
      "go_live",
    ]);
  });

  it("keeps administrator when a role's flags are saved (GEL-319)", () => {
    expect(normalisePermissions(["send_files", "administrator"])).toEqual([
      "administrator",
      "send_files",
    ]);
  });

  it("acts with every flag under administrator, which the base role never offers", () => {
    expect(effectiveSet(["send_files", "administrator"])).toEqual(
      ALL_PERMISSIONS,
    );
    expect(effectiveSet(["go_live", "send_files"])).toEqual([
      "send_files",
      "go_live",
    ]);
    expect(MEMBER_PERMISSIONS.map((p) => p.id)).toEqual(
      ALL_PERMISSIONS.filter((p) => p !== "administrator"),
    );
  });

  it("calls create_invites Einladen, and the invites hint names it (GEL-327)", () => {
    expect(translate(serverSettings, "permission.createInvites.label")).toBe(
      "Einladen",
    );
    const hint = translate(serverSettings, "invites.hint");
    expect(hint).toContain("„Einladen“");
    expect(hint).not.toMatch(/Jedes Mitglied/);
  });

  it("lets reacting stand apart from writing (GEL-329)", () => {
    const text = (key: (typeof PERMISSIONS)[number]["key"]) =>
      translate(serverSettings, `permission.${key}.hint`);
    expect(text("sendMessages")).not.toMatch(/Reaktion/);
    expect(text("addReactions")).toMatch(/ohne Nachrichten schreiben/);
  });

  it("splits speaking, the camera and voice activity from joining (GEL-84)", () => {
    const text = (key: (typeof PERMISSIONS)[number]["key"]) =>
      translate(serverSettings, `permission.${key}.hint`);
    expect(text("joinVoice")).not.toMatch(/reden|Kamera/);
    expect(text("speak")).toMatch(/hören Mitglieder nur zu/);
    // The ticket's "Nur Push-to-Talk" is this flag switched off.
    expect(text("voiceActivity")).toMatch(/nur Push-to-Talk/);
  });

  it("keeps the go_live id and calls it Live gehen", () => {
    const live = PERMISSIONS.find((p) => p.id === "go_live");
    expect(live?.key).toBe("goLive");
    const text = (key: (typeof PERMISSIONS)[number]["key"]) =>
      `${translate(serverSettings, `permission.${key}.label`)} ${translate(serverSettings, `permission.${key}.hint`)}`;
    expect(text("goLive")).toMatch(/^Live gehen .*Sprachkanal/);
    expect(PERMISSIONS.map((p) => text(p.key)).join(" ")).not.toMatch(
      /Go Live|Bildschirm teilen/,
    );
  });
});
