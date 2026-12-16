import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { auditText } from "./auditText.ts";
import type { AuditEntry } from "./types.ts";

const ada = { id: "ada", name: "Ada", avatar_url: null };
const bob = { id: "bob", name: "Bob", avatar_url: null };

const entry = (overrides: Partial<AuditEntry>): AuditEntry => ({
  id: 1,
  action: "channel.update",
  actor: ada,
  user: null,
  target: null,
  changes: null,
  reason: null,
  created_at: "2026-12-16T10:00:00Z",
  ...overrides,
});

afterEach(() => setLocale("de", { persist: false }));

describe("an audit entry's text", () => {
  it("says a rename in one sentence", () => {
    const renamed = entry({
      target: { id: "c1", name: "chat" },
      changes: { name: { old: "allgemein", new: "chat" } },
    });
    expect(auditText(renamed)).toEqual({
      sentence: "Ada hat #allgemein in #chat umbenannt",
      changes: [],
    });
    setLocale("en", { persist: false });
    expect(auditText(renamed).sentence).toBe("Ada renamed #allgemein to #chat");
  });

  it("names the role after the change and lists each other field", () => {
    const changed = auditText(
      entry({
        action: "role.update",
        target: { id: "r1", name: "Mods" },
        changes: {
          name: { old: "Moderation", new: "Mods" },
          color: { old: "blue", new: "red" },
          permissions: {
            old: ["moderate_members", "send_messages"],
            new: ["send_messages", "manage_channels"],
          },
          hoist: { old: false, new: true },
        },
      }),
    );
    expect(changed).toEqual({
      sentence: "Ada hat die Rolle Mods geändert",
      changes: [
        "Name: Moderation → Mods",
        "Farbe: Blau → Rot",
        "Berechtigungen: +Kanäle verwalten, −Mitglieder moderieren",
        "Getrennt angezeigt: aus → an",
      ],
    });
  });

  it("says whose permissions changed on the server: Alle Mitglieder's", () => {
    const changed = auditText(
      entry({
        action: "server.update",
        changes: { permissions: { old: [], new: ["speak"] } },
      }),
    );
    expect(changed).toEqual({
      sentence: "Ada hat den Server geändert",
      changes: ["Berechtigungen von „Alle Mitglieder“: +Sprechen"],
    });
  });

  it("names the member acted on, with the reason left to the row", () => {
    const ban = entry({ action: "member.ban", user: bob, reason: "Spam" });
    expect(auditText(ban)).toEqual({
      sentence: "Ada hat Bob gesperrt",
      changes: [],
    });
    const pruned = entry({ action: "member.prune", user: bob });
    expect(auditText(pruned).sentence).toBe(
      "Ada hat Bob wegen Inaktivität entfernt",
    );
  });

  it("says Gelöschtes Konto for a deleted actor or member", () => {
    const kick = entry({ action: "member.kick", actor: null, user: null });
    expect(auditText(kick).sentence).toBe(
      "Gelöschtes Konto hat Gelöschtes Konto vom Server entfernt",
    );
    setLocale("en", { persist: false });
    expect(auditText(kick).sentence).toBe(
      "Deleted account removed Deleted account from the server",
    );
  });

  it("reads an action or field from a newer server without failing", () => {
    const newer = entry({
      action: "sticker.create",
      changes: {
        size: { old: "small", new: "large" },
        constructor: { old: null, new: true },
      },
    });
    expect(auditText(newer)).toEqual({
      sentence: "Ada hat etwas geändert",
      changes: ["size: small → large", "constructor: keine → an"],
    });
    setLocale("en", { persist: false });
    expect(auditText(newer).sentence).toBe("Ada changed something");
  });

  it("shows a changed spam limit and the blocked words added", () => {
    expect(
      auditText(
        entry({
          action: "server.safety",
          changes: {
            mention_limit: { old: null, new: 20 },
            blocked_name_words: { old: ["bo"], new: ["bo", "spam"] },
          },
        }),
      ),
    ).toEqual({
      sentence: "Ada hat die Sicherheitseinstellungen geändert",
      changes: [
        "Erwähnungen pro Nachricht: keine → 20",
        "Gesperrte Wörter in Namen: +spam",
      ],
    });
  });

  it("names the join mode and the new role order in words", () => {
    expect(
      auditText(
        entry({
          action: "server.listing",
          changes: { join_mode: { old: "open", new: "request" } },
        }),
      ).changes,
    ).toEqual(["Beitritt: Offen → Auf Anfrage"]);
    expect(
      auditText(
        entry({
          action: "role.reorder",
          changes: { order: { old: ["A", "B"], new: ["B", "A"] } },
        }),
      ),
    ).toEqual({
      sentence: "Ada hat die Rollen neu geordnet",
      changes: ["Reihenfolge: B, A"],
    });
  });
});
