import { describe, expect, it } from "vitest";

import { translate } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import {
  ALL_PERMISSIONS,
  PERMISSIONS,
  can,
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
    expect(ALL_PERMISSIONS).toHaveLength(9);
    expect(ALL_PERMISSIONS).toContain("manage_messages");
  });

  it("holds the nine flags in the Rust order, moderate_members second", () => {
    expect(ALL_PERMISSIONS).toEqual([
      "manage_server",
      "moderate_members",
      "manage_channels",
      "manage_messages",
      "mention_everyone",
      "send_messages",
      "send_files",
      "join_voice",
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
      "Server umbenennen und sein Bild ändern, alle Einladungen sehen und widerrufen, Rollen anlegen, ordnen, vergeben und ihre Rechte schalten, auch die von „Alle Mitglieder“. Nur unter der eigenen höchsten Rolle und nur Rechte, die man selbst hat.",
    );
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
