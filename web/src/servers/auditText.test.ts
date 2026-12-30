import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { auditGroups, auditText } from "./auditText.ts";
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

afterEach(() => {
  vi.useRealTimers();
  setLocale("de", { persist: false });
});

describe("entries that say the same", () => {
  const given = (id: number, user: AuditEntry["user"], role = "Moderation") =>
    entry({
      id,
      action: "member.role_add",
      user,
      target: { id: "r1", name: role },
    });
  const cem = { id: "cem", name: "Cem", avatar_url: null };
  const shown = (entries: AuditEntry[]) =>
    auditGroups(entries).map(({ entry, users }) => [
      entry.id,
      users.map((user) => user?.name),
    ]);

  it("are one, with everyone it was done to, while they follow each other", () => {
    expect(shown([given(5, bob), given(4, cem), given(3, bob)])).toEqual([
      [5, ["Bob", "Cem"]],
    ]);
    expect(
      shown([given(5, bob), given(4, cem, "Technik"), given(3, cem)]),
    ).toEqual([
      [5, ["Bob"]],
      [4, ["Cem"]],
      [3, ["Cem"]],
    ]);
  });

  it("stay apart when they name no one, such as two channels' changes", () => {
    const renamed = { target: { id: "c1", name: "chat" } };
    expect(
      auditGroups([entry({ id: 2, ...renamed }), entry({ id: 1, ...renamed })]),
    ).toHaveLength(2);
  });
});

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

  it("says a move, and which category a channel left and joined (GEL-174)", () => {
    const moved = entry({
      action: "channel.move",
      target: { id: "c1", name: "chat" },
      changes: { category: { old: null, new: "Planung" } },
    });
    expect(auditText(moved)).toEqual({
      sentence: "Ada hat den Kanal #chat verschoben",
      changes: ["Kategorie: keine → Planung"],
    });
    const category = entry({
      action: "category.move",
      target: { id: "k1", name: "Planung" },
    });
    expect(auditText(category)).toEqual({
      sentence: "Ada hat die Kategorie Planung verschoben",
      changes: [],
    });
  });

  it("says whose forum post was deleted, and a forum's changed tags (GEL-272)", () => {
    expect(
      auditText(
        entry({
          action: "channel.post_delete",
          user: bob,
          target: { id: "p1", name: "Wie viele Karten?" },
        }),
      ).sentence,
    ).toBe("Ada hat den Beitrag „Wie viele Karten?“ von Bob gelöscht");
    expect(
      auditText(
        entry({
          action: "channel.post_delete",
          user: bob,
          target: { id: "p2", name: "" },
        }),
      ).sentence,
    ).toBe("Ada hat einen Beitrag ohne Titel von Bob gelöscht");
    expect(
      auditText(
        entry({
          target: { id: "c1", name: "hilfe" },
          changes: { tags: { old: ["Technik"], new: ["Technik", "Regeln"] } },
        }),
      ).changes.join(),
    ).toMatch(/Tags.*Regeln/);
  });

  it("says that the welcome text changed, not to what (GEL-156)", () => {
    const changed = entry({
      action: "server.update",
      changes: { welcome_text: { old: null, new: null } },
    });
    expect(auditText(changed).changes).toEqual(["Willkommenstext geändert"]);
    setLocale("en", { persist: false });
    expect(auditText(changed).changes).toEqual(["Welcome text changed"]);
  });

  it("says what changed about the rules, without their text (GEL-160)", () => {
    const changed = entry({
      action: "server.update",
      changes: {
        rules_text: { old: null, new: null },
        rules_required: { old: true, new: false },
      },
    });
    expect(auditText(changed).changes).toEqual([
      "Regeln geändert",
      "Regeln müssen akzeptiert werden: an → aus",
    ]);
    const asked = entry({ action: "server.rules_ask_again", changes: {} });
    expect(auditText(asked).sentence).toBe(
      "Ada hat alle Mitglieder die Regeln erneut akzeptieren lassen",
    );
  });

  it("says a voice channel's user limit and audio quality in words (GEL-158)", () => {
    const changed = entry({
      target: { id: "c1", name: "Sofa" },
      changes: {
        user_limit: { old: null, new: 5 },
        audio_quality: { old: "standard", new: "music" },
      },
    });
    expect(auditText(changed).changes).toMatchInlineSnapshot(`
      [
        "Benutzerlimit: keine → 5",
        "Audioqualität: Standard → Musik",
      ]
    `);
    setLocale("en", { persist: false });
    expect(auditText(changed).changes).toMatchInlineSnapshot(`
      [
        "User limit: none → 5",
        "Audio quality: Standard → Music",
      ]
    `);
  });

  it("names a new banner, its removal and the description (GEL-130)", () => {
    const of = (action: string, changes: AuditEntry["changes"] = null) =>
      auditText(entry({ action, changes }));
    expect(of("server.banner").sentence).toBe("Ada hat das Banner geändert");
    expect(of("server.banner_remove").sentence).toBe(
      "Ada hat das Banner entfernt",
    );
    expect(
      of("server.update", { description: { old: "", new: "Filme." } }).changes,
    ).toEqual(["Beschreibung: keine → Filme."]);
  });

  it("names the emoji added, renamed and deleted (GEL-349)", () => {
    const of = (
      action: string,
      name: string,
      changes: AuditEntry["changes"] = null,
    ) => auditText(entry({ action, target: { id: "e1", name }, changes }));
    expect(of("server.emoji_add", "party").sentence).toBe(
      "Ada hat das Emoji party hinzugefügt",
    );
    expect(
      of("server.emoji_rename", "fest", {
        name: { old: "party", new: "fest" },
      }),
    ).toEqual({
      sentence: "Ada hat das Emoji party in fest umbenannt",
      changes: [],
    });
    expect(of("server.emoji_delete", "fest").sentence).toBe(
      "Ada hat das Emoji fest gelöscht",
    );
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
          self_assignable: { old: false, new: true },
          description: { old: "", new: "Für Spieleabende" },
        },
      }),
    );
    expect(changed).toEqual({
      sentence: "Ada hat die Rolle Mods geändert",
      changes: [
        "Name: Moderation → Mods",
        "Farbe: Blau → Rot",
        "Berechtigungen: +Kanäle verwalten, −Mitglieder moderieren",
        "Getrennt anzeigen: aus → an",
        "Selbst wählbar: aus → an",
        "Beschreibung: keine → Für Spieleabende",
      ],
    });
  });

  it("names a role's second colour and icon, and their removal (GEL-82)", () => {
    const changed = auditText(
      entry({
        action: "role.update",
        target: { id: "r1", name: "Mods" },
        changes: {
          color2: { old: "", new: "violet" },
          icon: { old: "🛡️", new: "" },
        },
      }),
    );
    expect(changed.changes).toEqual([
      "Zweite Farbe: keine → Violett",
      "Rollensymbol: 🛡️ → keine",
    ]);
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

  it("names the roles a new invite gives (GEL-127)", () => {
    const made = entry({
      action: "invite.create",
      target: { id: null, name: "abcdefghjkmn" },
      changes: { roles: { old: [], new: ["Stammgäste", "Gäste"] } },
    });
    expect(auditText(made)).toEqual({
      sentence: "Ada hat die Einladung abcdefghjkmn erstellt",
      changes: ["Rollen: +Stammgäste, +Gäste"],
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

  it("names whose nickname a moderator reset, and the one it was (GEL-91)", () => {
    const reset = entry({
      action: "member.nickname_reset",
      user: bob,
      changes: { nickname: { old: "Bobby", new: null } },
    });
    expect(auditText(reset)).toEqual({
      sentence: "Ada hat den Spitznamen von Bob zurückgesetzt",
      changes: ["Spitzname: Bobby → keine"],
    });
  });

  it("names the end of a timeout given and who lifted one", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 11, 16, 9, 0));
    const until = (day: number) =>
      entry({
        action: "member.timeout",
        user: bob,
        reason: "Spam",
        changes: {
          timeout_until: {
            old: null,
            new: new Date(2026, 11, day, 18, 30).toISOString(),
          },
        },
      });
    expect(auditText(until(16))).toEqual({
      sentence: "Ada hat Bob eine Auszeit bis 18:30 Uhr gegeben",
      changes: [],
    });
    expect(auditText(until(17)).sentence).toBe(
      "Ada hat Bob eine Auszeit bis Do., 17. Dez., 18:30 Uhr gegeben",
    );
    const lifted = entry({ action: "member.timeout_lift", user: bob });
    expect(auditText(lifted)).toEqual({
      sentence: "Ada hat die Auszeit von Bob aufgehoben",
      changes: [],
    });

    setLocale("en", { persist: false });
    expect(auditText(until(16)).sentence).toBe(
      "Ada gave Bob a timeout until 18:30",
    );
    expect(auditText(lifted).sentence).toBe("Ada lifted Bob’s timeout");
  });

  it("says whose reaction a moderator removed, or that all of one emoji went (GEL-149)", () => {
    const one = entry({
      action: "message.reaction_remove",
      user: bob,
      target: { id: "m1", name: "😀" },
    });
    const all = entry({
      action: "message.reaction_clear",
      target: { id: "m1", name: "😀" },
    });
    expect(auditText(one)).toEqual({
      sentence: "Ada hat die Reaktion 😀 von Bob entfernt",
      changes: [],
    });
    expect(auditText(all).sentence).toBe("Ada hat alle Reaktionen 😀 entfernt");
    setLocale("en", { persist: false });
    expect(auditText(one).sentence).toBe("Ada removed Bob’s 😀 reaction");
    expect(auditText(all).sentence).toBe("Ada removed all 😀 reactions");
  });

  // GEL-157: a pause of joins says until when and whether DMs too.
  it("says until when joins were paused, with DMs, and who resumed them", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 11, 16, 9, 0));
    const paused = (until: string | null, dms: boolean) =>
      entry({
        action: "server.joins_pause",
        changes: {
          joins_paused_until: { old: null, new: until },
          dms_paused: { old: false, new: dms },
        },
      });
    const at = new Date(2026, 11, 16, 15, 0).toISOString();
    expect(auditText(paused(at, false))).toEqual({
      sentence: "Ada hat Beitritte bis 15:00 Uhr pausiert",
      changes: [],
    });
    expect(auditText(paused(at, true)).sentence).toBe(
      "Ada hat Beitritte und neue Direktnachrichten bis 15:00 Uhr pausiert",
    );
    expect(auditText(paused(null, false)).sentence).toBe(
      "Ada hat Beitritte pausiert, bis sie fortgesetzt werden",
    );
    const resumed = entry({ action: "server.joins_resume" });
    expect(auditText(resumed)).toEqual({
      sentence: "Ada hat Beitritte fortgesetzt",
      changes: [],
    });

    setLocale("en", { persist: false });
    expect(auditText(paused(at, true)).sentence).toBe(
      "Ada paused joins and new direct messages until 15:00",
    );
    expect(auditText(paused(null, false)).sentence).toBe(
      "Ada paused joins until they are resumed",
    );
    expect(auditText(resumed).sentence).toBe("Ada resumed joins");
  });

  it("names the waiting period and account age a safety change set (GEL-157)", () => {
    const changed = entry({
      action: "server.safety",
      changes: {
        wait_minutes: { old: null, new: 60 },
        min_account_age_days: { old: 1, new: 7 },
      },
    });
    expect(auditText(changed).changes).toEqual([
      "Wartezeit für neue Mitglieder: keine → 1 Stunde",
      "Mindestalter des Kontos: 1 Tag → 7 Tage",
    ]);
  });

  it("names the server's default notifications by their level (GEL-203)", () => {
    const changed = entry({
      action: "server.update",
      changes: { default_notify_level: { old: "all", new: "mentions" } },
    });
    expect(auditText(changed).changes).toEqual([
      "Standard-Benachrichtigungen: Alle Nachrichten → Nur @Erwähnungen",
    ]);
    setLocale("en", { persist: false });
    expect(auditText(changed).changes).toEqual([
      "Default notifications: All messages → Only @mentions",
    ]);
  });

  it("names the AFK channel and the time in minutes (GEL-198)", () => {
    const changed = entry({
      action: "server.update",
      changes: {
        afk_channel: { old: null, new: "Pause" },
        afk_timeout_s: { old: 900, new: 1800 },
      },
    });
    expect(auditText(changed).changes).toEqual([
      "AFK-Kanal: keine → Pause",
      "Zeit bis AFK: 15 Minuten → 30 Minuten",
    ]);
  });

  it("names the channel of the welcome messages (GEL-138)", () => {
    const changed = entry({
      action: "server.update",
      changes: { system_channel: { old: "allgemein", new: null } },
    });
    expect(auditText(changed).changes).toEqual([
      "Willkommensnachrichten: allgemein → keine",
    ]);
  });

  it("says what a moderator did in voice, and where (GEL-145)", () => {
    const lounge = { id: "v1", name: "Lounge" };
    const said = (action: string) =>
      auditText(entry({ action, user: bob, target: lounge })).sentence;
    expect(
      [
        "member.voice_disconnect",
        "member.voice_move",
        "member.voice_mute",
        "member.voice_unmute",
        "member.voice_deafen",
        "member.voice_undeafen",
      ].map(said),
    ).toEqual([
      "Ada hat Bob vom Sprachkanal Lounge getrennt",
      "Ada hat Bob in den Sprachkanal Lounge verschoben",
      "Ada hat Bob für alle stummgeschaltet",
      "Ada hat die Stummschaltung von Bob für alle aufgehoben",
      "Ada hat Bob für alle taub geschaltet",
      "Ada hat die Taubschaltung von Bob für alle aufgehoben",
    ]);
    setLocale("en", { persist: false });
    expect(said("member.voice_move")).toBe(
      "Ada moved Bob to the voice channel Lounge",
    );
  });

  it("names who cleared the whiteboard (GEL-284)", () => {
    expect(auditText(entry({ action: "server.whiteboard_clear" }))).toEqual({
      sentence: "Ada hat das Whiteboard geleert",
      changes: [],
    });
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

  it("names the join mode, the topic and the new role order in words", () => {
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
          action: "server.listing",
          changes: { topic: { old: "other", new: "music" } },
        }),
      ).changes,
    ).toEqual(["Thema: Sonstiges → Musik"]);
    expect(
      auditText(
        entry({
          action: "server.listing",
          changes: {
            tag: { old: null, new: "FILM" },
            tag_emoji: { old: null, new: "🎬" },
          },
        }),
      ).changes,
    ).toEqual([
      "Server-Tag: keine → FILM",
      "Emoji des Server-Tags: keine → 🎬",
    ]);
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
