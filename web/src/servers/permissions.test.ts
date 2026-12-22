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
    expect(ALL_PERMISSIONS).toHaveLength(19);
    expect(ALL_PERMISSIONS).toContain("manage_messages");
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
    const hint = (key: (typeof PERMISSIONS)[number]["key"]) =>
      translate(serverSettings, `permission.${key}.hint`);
    expect(translate(serverSettings, "permission.moderateMembers.label")).toBe(
      "Mitglieder moderieren",
    );
    // Both reach only below the holder's own rank (GEL-317).
    expect(hint("moderateMembers")).toBe(
      "Mitglieder unter der eigenen höchsten Rolle entfernen und sperren, Sperren aufheben und Beitrittsanfragen annehmen oder ablehnen.",
    );
    expect(hint("manageServer")).toBe(
      "Server umbenennen, sein Bild, sein Banner und seine Beschreibung ändern, alle Einladungen sehen und widerrufen, Rollen anlegen, ordnen, vergeben und ihre Rechte schalten, auch die von „Alle Mitglieder“. Nur unter der eigenen höchsten Rolle und nur Rechte, die man selbst hat.",
    );
  });

  it("calls view_channels Kanäle sehen and lets Alle Mitglieder hold it (GEL-103)", () => {
    expect(translate(serverSettings, "permission.viewChannels.label")).toBe(
      "Kanäle sehen",
    );
    expect(translate(serverSettings, "permission.viewChannels.hint")).toBe(
      "Ohne dieses Recht sieht man keinen Kanal. Mit ihm gilt der Zugriff jedes Kanals.",
    );
    expect(MEMBER_PERMISSIONS.map((p) => p.id)).toContain("view_channels");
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
    expect(translate(serverSettings, "permission.administrator.hint")).toBe(
      "Jedes Recht und jeder Kanal, auch eingeschränkte und neue. Nur der Inhaber vergibt es, der Server bleibt seiner.",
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
    expect(translate(serverSettings, "permission.addReactions.label")).toBe(
      "Reagieren",
    );
    expect(text("sendMessages")).not.toMatch(/Reaktion/);
    expect(text("addReactions")).toMatch(/ohne Nachrichten schreiben/);
    expect(translate(serverSettings, "permission.embedLinks.label")).toBe(
      "Link-Vorschauen",
    );
    expect(translate(serverSettings, "permission.readHistory.label")).toBe(
      "Verlauf lesen",
    );
  });

  it("splits speaking, the camera and voice activity from joining (GEL-84)", () => {
    const text = (key: (typeof PERMISSIONS)[number]["key"]) =>
      translate(serverSettings, `permission.${key}.hint`);
    expect(text("joinVoice")).not.toMatch(/reden|Kamera/);
    expect(translate(serverSettings, "permission.speak.label")).toBe(
      "Sprechen",
    );
    expect(text("speak")).toMatch(/hören Mitglieder nur zu/);
    expect(translate(serverSettings, "permission.camera.label")).toBe("Kamera");
    expect(translate(serverSettings, "permission.voiceActivity.label")).toBe(
      "Sprachaktivität",
    );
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
