import { afterEach, describe, expect, it } from "vitest";

import { ApiError } from "../api/client.ts";
import { setLocale } from "../i18n/locale.ts";
import type { User } from "./types.ts";

import {
  OIDC_ERRORS,
  PASSWORD_MAX,
  apiErrorMessage,
  avatarFieldAfterRemoval,
  editedProfileFields,
  errorMessage,
  fieldMessage,
  fieldMessages,
  isOidcError,
  oidcErrorMessage,
  profileFieldsOf,
  profilePatch,
  shownReference,
  validateProfileFields,
  validateAvatarUrl,
  validateEmail,
  validateName,
  validateNewEmail,
  validatePassword,
  withProfileEdit,
} from "./rules.ts";

describe("validation rules (mirror of backend/api/src/auth/validate.rs)", () => {
  it("email", () => {
    expect(validateEmail(" Ada@Example.com ")).toBeNull();
    expect(validateEmail("")).toBe("required");
    expect(validateEmail("   ")).toBe("required");
    expect(validateEmail("nope")).toBe("invalid");
    expect(validateEmail("@example.com")).toBe("invalid");
    expect(validateEmail("ada@")).toBe("invalid");
    expect(validateEmail("ada@localhost")).toBe("invalid");
    expect(validateEmail("ada@@example.com")).toBe("invalid");
    expect(validateEmail("a da@example.com")).toBe("invalid");
    expect(validateEmail(`${"a".repeat(254)}@example.com`)).toBe("too_long");
  });

  // Registration (new_email): one bare mailbox, as the server stores it.
  // Sign-in keeps the lenient check so older accounts stay reachable.
  it("a new email is one bare address", () => {
    expect(validateNewEmail(" Ada.Lovelace+chat@Example.org ")).toBeNull();
    expect(validateNewEmail("victim@bücher.de")).toBeNull();
    expect(validateNewEmail("o'neil_x-y@example.org")).toBeNull();
    for (const raw of [
      "a<victim@example.org>",
      "<victim@example.org>",
      '"victim"@example.org',
      '"a b"@example.org',
      "victim(comment)@example.org",
      "victim@ex%61mple.org",
      ".victim@example.org",
      "vic..tim@example.org",
      `${"a".repeat(65)}@example.org`,
    ]) {
      expect(validateNewEmail(raw), raw).toBe("invalid");
      expect(fieldMessage("email", "invalid")).toBe(
        "Das sieht nicht wie eine E-Mail-Adresse aus.",
      );
    }
    expect(validateEmail("a<victim@example.org>")).toBeNull();
    expect(validateNewEmail("")).toBe("required");
  });

  it("password counts characters, not bytes", () => {
    expect(validatePassword("12345678")).toBeNull();
    expect(validatePassword("pässwörd")).toBeNull();
    expect(validatePassword("")).toBe("required");
    expect(validatePassword("1234567")).toBe("too_short");
    expect(validatePassword("x".repeat(PASSWORD_MAX + 1))).toBe("too_long");
  });

  it("name", () => {
    expect(validateName("  Ada ")).toBeNull();
    expect(validateName("   ")).toBe("required");
    expect(validateName("a\nb")).toBe("invalid");
    expect(validateName("x".repeat(65))).toBe("too_long");
  });

  it("avatar url accepts https only, or empty", () => {
    expect(validateAvatarUrl("")).toBeNull();
    expect(validateAvatarUrl("  ")).toBeNull();
    expect(validateAvatarUrl("https://cdn.example/a.png")).toBeNull();
    expect(validateAvatarUrl("HTTPS://cdn.example/a.png")).toBeNull();
    expect(validateAvatarUrl("javascript:alert(1)")).toBe("invalid");
    expect(validateAvatarUrl("ftp://x/y")).toBe("invalid");
    expect(validateAvatarUrl("https://")).toBe("invalid");
    expect(validateAvatarUrl("https:///etc")).toBe("invalid");
    expect(validateAvatarUrl("http://cdn.example/a.png")).toBe("invalid");
    expect(validateAvatarUrl("https://a b")).toBe("invalid");
  });

  it("avatar url accepts the API's own uploaded path, nothing else relative", () => {
    const uploaded =
      "/api/avatars/0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60/7c9e6679-7425-40de-944b-e07fc1f90ae7";
    expect(validateAvatarUrl(uploaded)).toBeNull();
    expect(validateAvatarUrl("/api/avatars/x/y")).toBe("invalid");
    expect(validateAvatarUrl("/etc/passwd")).toBe("invalid");
    expect(validateAvatarUrl(`${uploaded}/../x`)).toBe("invalid");
  });
});

describe("copy", () => {
  it("has German text for every field code", () => {
    expect(fieldMessage("email", "required")).toBe(
      "E-Mail-Adresse: Angabe fehlt.",
    );
    expect(fieldMessage("password", "too_short")).toBe("Mindestens 8 Zeichen.");
    expect(fieldMessage("password", "too_common")).toBe(
      "Dieses Passwort ist zu verbreitet. Wähle ein anderes.",
    );
    expect(fieldMessage("age_confirmed", "required")).toBe(
      "Bestätige dein Alter, um ein Konto anzulegen.",
    );
    expect(fieldMessage("email", "taken")).toMatch(/schon registriert/);
    expect(fieldMessage("avatar_url", "invalid")).toMatch(/https-URL/);
    expect(fieldMessage("current_password", "wrong")).toBe(
      "Das Passwort stimmt nicht.",
    );
    expect(fieldMessage("unknown_field", "invalid")).toBe(
      "Die Anfrage war ungültig.",
    );
  });

  it("has copy for the role routes' field codes", () => {
    expect(fieldMessage("name", "taken")).toBe(
      "Diesen Namen hat schon eine Rolle.",
    );
    expect(fieldMessage("roles", "too_many")).toBe(
      "Ein Server hat höchstens 50 Rollen.",
    );
    expect(fieldMessage("role_ids", "invalid")).toBe(
      "Eine Rolle wurde inzwischen gelöscht. Prüfe die Auswahl und speichere noch einmal.",
    );
    expect(fieldMessage("color", "invalid")).toBe("Farbe: ungültige Angabe.");
    expect(fieldMessage("permissions", "invalid")).toBe(
      "Rechte: ungültige Angabe.",
    );
    expect(fieldMessage("name", "too_long")).toBe("Name: zu lang.");
  });

  // The server's bind turns down an image too large in pixels by its place.
  it("names an image with too many pixels", () => {
    expect(fieldMessage("attachment_ids.1", "too_long")).toBe(
      "Das Bild hat zu viele Pixel (max. 16384 px pro Seite, 64 Megapixel).",
    );
  });

  it("maps server field codes to messages", () => {
    expect(fieldMessages({ email: "taken", name: "required" })).toEqual({
      email: "Diese E-Mail-Adresse ist schon registriert.",
      name: "Name: Angabe fehlt.",
    });
  });

  it("has German text for every form-level code", () => {
    expect(errorMessage("invalid_credentials")).toBe(
      "E-Mail oder Passwort ist falsch.",
    );
    expect(errorMessage("timeout")).toMatch(/antwortet nicht/);
    expect(errorMessage("network")).toMatch(/Keine Verbindung/);
    expect(errorMessage("rate_limited")).toMatch(/Zu viele Anfragen/);
    expect(errorMessage("quota_exceeded")).toMatch(/Tageslimit/);
    expect(errorMessage("insecure_transport")).toMatch(/https:\/\//);
  });
});

describe("profilePatch", () => {
  const uploaded =
    "/api/avatars/0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60/7c9e6679-7425-40de-944b-e07fc1f90ae7";
  const saved: User = {
    id: "0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60",
    email: "ada@example.com",
    name: "Ada",
    username: "ada",
    username_chosen: true,
    avatar_url: uploaded,
    created_at: "2026-01-01T00:00:00Z",
    locale: "de",
    pronouns: "sie/ihr",
  };

  it("is empty for an untouched form, so nothing waits for the save bar", () => {
    expect(profilePatch(profileFieldsOf(saved), saved)).toEqual({});
    expect(
      profilePatch({ ...profileFieldsOf(saved), name: " Ada " }, saved),
    ).toEqual({});
  });

  it("leaves an unchanged avatar out, so a stale form cannot undo an upload", () => {
    const form = { ...profileFieldsOf(saved), name: "Grace" };
    expect(profilePatch(form, saved)).toEqual({ name: "Grace" });
  });

  // GEL-111: at 18:30 the status set until 18:00 is over, whether or not
  // the server has taken it off the account yet.
  it("sends no status that ended while the form was open", () => {
    const evening = new Date(2026, 11, 21, 18, 30);
    const until = new Date(2026, 11, 21, 18, 0).toISOString();
    const train = { ...saved, status_text: "Im Zug", status_emoji: "🚆" };
    for (const now of [
      { ...train, status_until: until },
      { ...saved, status_text: null, status_emoji: null, status_until: null },
    ]) {
      const form = editedProfileFields(now, { bio: "Hallo" }, evening);
      expect(form.status).toEqual({ text: "", emoji: "", end: "today" });
      expect(profilePatch(form, now, evening)).toEqual({ bio: "Hallo" });
    }
  });

  it("ends an edited status today once the end it kept has passed", () => {
    const evening = new Date(2026, 11, 21, 18, 30);
    const status = { text: "Im Bus", emoji: "🚌", end: "kept" } as const;
    const form = editedProfileFields(saved, { status }, evening);
    expect(form.status.end).toBe("today");
    expect(profilePatch(form, saved, evening)).toEqual({
      status_text: "Im Bus",
      status_emoji: "🚌",
      status_until: new Date(2026, 11, 22).toISOString(),
    });
  });

  it("forgets an edit that was put back", () => {
    const typed = withProfileEdit({}, "name", "Ada L", saved);
    expect(typed).toEqual({ name: "Ada L" });
    expect(withProfileEdit(typed, "name", "Ada", saved)).toEqual({});
  });

  it("sends name, link and card fields together, trimmed", () => {
    const form = {
      ...profileFieldsOf(saved),
      name: " Grace ",
      avatar_url: " https://cdn.example/a.png ",
      pronouns: "they",
    };
    expect(profilePatch(form, saved)).toEqual({
      name: "Grace",
      avatar_url: "https://cdn.example/a.png",
      pronouns: "they",
    });
  });

  it("sends the username as the server keeps it, and only a changed one", () => {
    const named = (username: string) =>
      profilePatch({ ...profileFieldsOf(saved), username }, saved);
    expect(named(" @Ada ")).toEqual({});
    expect(named("@Ada.L")).toEqual({ username: "ada.l" });
  });

  it("checks name and link next to the card fields", () => {
    const form = {
      ...profileFieldsOf(saved),
      name: " ",
      username: "a..b",
      avatar_url: "http://cdn.example/a.png",
      accent_color: "red",
    };
    expect(validateProfileFields(form)).toEqual({
      name: "required",
      username: "invalid",
      avatar_url: "invalid",
      accent_color: "invalid",
    });
    expect(validateProfileFields(profileFieldsOf(saved))).toEqual({});
  });
});

describe("avatar removal", () => {
  const uploaded =
    "/api/avatars/0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60/7c9e6679-7425-40de-944b-e07fc1f90ae7";
  const link = "https://cdn.example/a.png";

  it("empties the field for the removed picture, upload or link alike", () => {
    expect(avatarFieldAfterRemoval(uploaded, uploaded)).toBe("");
    expect(avatarFieldAfterRemoval(link, link)).toBe("");
    expect(avatarFieldAfterRemoval(` ${link} `, link)).toBe("");
    expect(avatarFieldAfterRemoval("", link)).toBe("");
  });

  it("keeps a different link typed while the removal ran", () => {
    expect(avatarFieldAfterRemoval(link, uploaded)).toBe(link);
    expect(avatarFieldAfterRemoval("https://cdn.exa", link)).toBe(
      "https://cdn.exa",
    );
  });
});

describe("copy in English", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("field and error messages follow the interface's language", () => {
    expect(fieldMessage("name", "required")).toBe("Name: Angabe fehlt.");
    setLocale("en", { persist: false });
    expect(fieldMessage("email", "required")).toBe("Email address: required.");
    expect(fieldMessage("password", "too_short")).toBe(
      "At least 8 characters.",
    );
    expect(fieldMessage("password", "too_common")).toBe(
      "This password is too common. Choose another one.",
    );
    expect(fieldMessage("whatever", "invalid")).toBe(
      "The request was not valid.",
    );
    expect(fieldMessage("role_ids", "invalid")).toBe(
      "A role was deleted in the meantime. Check the selection and save again.",
    );
    expect(errorMessage("invalid_credentials")).toBe(
      "Wrong email or password.",
    );
    expect(errorMessage("bad_request")).toBe(errorMessage("internal"));
  });

  it("a file over the limit names the server's own limit (GEL-614)", () => {
    const mib = 1024 * 1024;
    const limits = { file: 100 * mib, message: 400 * mib };
    expect(fieldMessage("size", "too_long", limits)).toBe(
      "Die Datei ist zu groß (max. 100 MB).",
    );
    expect(fieldMessage("attachment_ids", "too_large", limits)).toBe(
      "Alle Dateien zusammen sind zu groß (max. 400 MB).",
    );
    expect(fieldMessage("size", "too_long")).toBe(
      "Die Datei ist größer, als dieser Server erlaubt.",
    );
    setLocale("en", { persist: false });
    expect(fieldMessage("size", "too_long", limits)).toBe(
      "The file is too large (max. 100 MB).",
    );
    expect(
      fieldMessage("size", "too_long", { file: 1024 * mib, message: 0 }),
    ).toBe("The file is too large (max. 1 GB).");
    expect(fieldMessage("attachment_ids", "too_large")).toBe(
      "All files together are larger than this server allows.",
    );
  });
});

describe("admission and operator codes (#517)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("has German and English text for the new form-level codes", () => {
    expect(errorMessage("invitation_required")).toBe(
      "Zum Registrieren brauchst du eine Einladung.",
    );
    expect(errorMessage("invitation_invalid")).toBe(
      "Diese Einladung ist unbekannt, abgelaufen oder schon benutzt.",
    );
    expect(errorMessage("account_disabled")).toBe("Dieses Konto ist gesperrt.");
    expect(errorMessage("server_blocked")).toBe(
      "Dieser Server wurde vom Betreiber gesperrt.",
    );
    setLocale("en", { persist: false });
    expect(errorMessage("invitation_required")).toBe(
      "You need an invitation to register.",
    );
    expect(errorMessage("invitation_invalid")).toBe(
      "This invitation is unknown, expired or already used.",
    );
    expect(errorMessage("account_disabled")).toBe(
      "This account has been disabled.",
    );
    expect(errorMessage("server_blocked")).toBe(
      "This server has been blocked by the operator.",
    );
  });

  it("says a deactivated account is deactivated, signing in or asked for (GEL-287)", () => {
    expect(errorMessage("account_deactivated")).toBe(
      "Dieses Konto ist deaktiviert.",
    );
    expect(
      apiErrorMessage(new ApiError("user_deactivated", 409, "Deactivated.")),
    ).toBe("Dieses Konto ist deaktiviert.");
    expect(isOidcError("account_deactivated")).toBe(true);
    expect(oidcErrorMessage("account_deactivated")).toBe(
      "Dieses Konto ist deaktiviert.",
    );
    setLocale("en", { persist: false });
    expect(errorMessage("account_deactivated")).toBe(
      "This account is deactivated.",
    );
    expect(errorMessage("user_deactivated")).toBe(
      "This account is deactivated.",
    );
  });

  it("names a refused group member as the server does, never why (GEL-311)", () => {
    const refused = new ApiError(
      "group_member_refused",
      403,
      "Anna kann nicht hinzugefügt werden.",
    );
    expect(apiErrorMessage(refused)).toBe(
      "Anna kann nicht hinzugefügt werden.",
    );
    expect(apiErrorMessage(new ApiError("group_full", 409, "Full."))).toBe(
      "Die Gruppe ist voll: höchstens 10 Mitglieder.",
    );
  });

  it("says a DM's peer deleted their account (GEL-291)", () => {
    expect(apiErrorMessage(new ApiError("peer_deleted", 409, "Deleted."))).toBe(
      "Dieses Konto wurde gelöscht.",
    );
    setLocale("en", { persist: false });
    expect(errorMessage("peer_deleted")).toBe("This account was deleted.");
  });

  it("puts the API's invitation field codes at the invitation field", () => {
    expect(fieldMessages({ invitation: "required", email: "invalid" })).toEqual(
      {
        invitation: "Zum Registrieren brauchst du eine Einladung.",
        email: fieldMessage("email", "invalid"),
      },
    );
    expect(fieldMessage("invitation", "invalid")).toBe(
      "Diese Einladung ist unbekannt, abgelaufen oder schon benutzt.",
    );
    expect(fieldMessage("invitation", "too_long")).toBe(
      "Einladungscode: zu lang.",
    );
  });
});

describe("sign-in through a provider (#518)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  const CODES = [
    "oidc_unavailable",
    "oidc_email_unverified",
    "oidc_account_unverified",
    "identity_taken",
    "password_required",
    "reauth_required",
    "oidc_wrong_origin",
    "session_changed",
  ] as const;

  it("has its own copy for every new error code, in both languages", () => {
    for (const locale of ["de", "en"] as const) {
      setLocale(locale, { persist: false });
      const texts = CODES.map((code) => errorMessage(code));
      expect(new Set(texts).size).toBe(CODES.length);
      for (const text of texts) expect(text).not.toBe(errorMessage("internal"));
    }
  });

  it("says why a provider sign-in came back", () => {
    for (const locale of ["de", "en"] as const) {
      setLocale(locale, { persist: false });
      for (const code of OIDC_ERRORS) {
        expect(oidcErrorMessage(code), code).not.toBe(errorMessage("internal"));
      }
    }
    setLocale("de", { persist: false });
    expect(oidcErrorMessage("cancelled")).toBe("Anmeldung abgebrochen.");
    expect(oidcErrorMessage("account_unverified")).toBe(
      errorMessage("oidc_account_unverified"),
    );
    expect(oidcErrorMessage("invitation_required")).toBe(
      errorMessage("invitation_required"),
    );
  });

  it("knows only the listed oidc_error codes", () => {
    expect(isOidcError("expired")).toBe(true);
    expect(isOidcError("registration_closed")).toBe(false);
    expect(isOidcError(42)).toBe(false);
  });
});

describe("directory codes (#520)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("has German and English text for the join refusals", () => {
    expect(errorMessage("join_request_required")).toBe(
      "Diesem Server trittst du nur auf Anfrage bei.",
    );
    expect(errorMessage("join_request_declined")).toBe(
      "Deine Anfrage wurde nicht angenommen. Du kannst in ein paar Tagen wieder anfragen.",
    );
    expect(errorMessage("join_requests_full")).toBe(
      "Gerade sind zu viele Anfragen offen. Bitte später noch einmal versuchen.",
    );
    expect(errorMessage("already_member")).toBe(
      "Du bist schon Mitglied dieses Servers.",
    );
    setLocale("en", { persist: false });
    expect(errorMessage("join_request_required")).toBe(
      "This server can only be joined by request.",
    );
    expect(errorMessage("already_member")).toBe(
      "You are already a member of this server.",
    );
  });
  it("names the day a declined request may ask again", () => {
    const now = Date.UTC(2026, 10, 11, 12);
    const week = 7 * 24 * 3600;
    expect(
      apiErrorMessage({ code: "join_request_declined", retryAfter: week }, now),
    ).toBe(
      "Deine Anfrage wurde nicht angenommen. Du kannst ab dem 18. November 2026 wieder anfragen.",
    );
    expect(
      apiErrorMessage({ code: "join_request_declined", retryAfter: null }, now),
    ).toBe(errorMessage("join_request_declined"));
    setLocale("en", { persist: false });
    expect(
      apiErrorMessage({ code: "join_request_declined", retryAfter: week }, now),
    ).toBe(
      "Your request was not accepted. You can ask again from 18 November 2026.",
    );
    expect(
      apiErrorMessage({ code: "already_member", retryAfter: null }, now),
    ).toBe("You are already a member of this server.");
  });
  // GEL-269: the wait comes in the body, like a friend request's.
  it("says when a username changed too often may change again", () => {
    const limited = (retryAfter: number | null) =>
      apiErrorMessage({ code: "username_change_limit", retryAfter });
    const start =
      "Du hast deinen Benutzernamen schon zweimal in 7 Tagen geändert.";
    expect(limited(4 * 86_400 - 5)).toBe(`${start} Wieder möglich in 4 Tagen.`);
    expect(limited(5 * 3600)).toBe(`${start} Wieder möglich in 5 Stunden.`);
    expect(limited(90)).toBe(`${start} Wieder möglich in 2 Minuten.`);
    expect(limited(null)).toBe(start);
    setLocale("en", { persist: false });
    expect(limited(86_400)).toBe(
      "You changed your username twice in 7 days. Possible again in 1 day.",
    );
  });
  // GEL-265: minutes within the hour, else the time of day.
  it("says when a declined friend request may be sent again", () => {
    const at = new Date(2026, 10, 11, 17, 29, 20).getTime();
    const declined = (retryAfter: number | null) =>
      apiErrorMessage({ code: "friend_request_declined", retryAfter }, at);
    expect(declined(40 * 60)).toBe(
      "Eine neue Freundschaftsanfrage geht in 40 Minuten wieder.",
    );
    expect(declined(30)).toBe(
      "Eine neue Freundschaftsanfrage geht in 1 Minute wieder.",
    );
    // 17:29:20 and 60:30 later is 18:29:50: never named earlier than it is.
    expect(declined(3630)).toBe(
      "Eine neue Freundschaftsanfrage geht ab 18:30 wieder.",
    );
    expect(declined(null)).toBe(errorMessage("friend_request_declined"));
    setLocale("en", { persist: false });
    expect(declined(40 * 60)).toBe(
      "You can send a new friend request in 40 minutes.",
    );
    expect(declined(3600)).toBe(
      "You can send a new friend request from 18:30.",
    );
  });

  it("says at the field that a friend code belongs to no one", () => {
    expect(fieldMessage("code", "unknown")).toBe(
      "Zu diesem Code gibt es kein Konto. Prüf, ob er stimmt.",
    );
    setLocale("en", { persist: false });
    expect(fieldMessage("code", "unknown")).toBe(
      "No account has this code. Check that it is right.",
    );
  });
});

describe("a server fault's reference (GEL-216)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  const fault = (
    code: ConstructorParameters<typeof ApiError>[0],
    status: number,
    body: Record<string, unknown>,
  ) => new ApiError(code, status, "…", {}, null, body);

  it("names the request of a server fault in both languages", () => {
    const error = fault("internal", 500, {
      error: "internal",
      request_id: "0123456789abcdef",
    });
    expect(error.reference).toBe("0123456789abcdef");
    expect(apiErrorMessage(error)).toBe(
      "Auf dem Server ist etwas schiefgelaufen. Referenz: 0123456789abcdef",
    );
    setLocale("en", { persist: false });
    expect(apiErrorMessage(error)).toBe(
      "Something went wrong on the server. Reference: 0123456789abcdef",
    );
  });

  it("keeps the present texts where there is no reference to show", () => {
    // A fault without an id: an older server, a proxy's error page.
    expect(apiErrorMessage(fault("internal", 500, {}))).toBe(
      errorMessage("internal"),
    );
    expect(apiErrorMessage(fault("internal", 500, { request_id: "" }))).toBe(
      errorMessage("internal"),
    );
    // A refusal never shows one, whatever its body says.
    const refused = fault("bad_request", 400, {
      request_id: "0123456789abcdef",
    });
    expect(refused.reference).toBeNull();
    expect(apiErrorMessage(refused)).toBe(errorMessage("internal"));
    // A fault with a sentence of its own keeps it.
    const upstream = fault("upstream_unavailable", 502, {
      request_id: "0123456789abcdef",
    });
    expect(apiErrorMessage(upstream)).toBe(
      errorMessage("upstream_unavailable"),
    );
    expect(shownReference(upstream)).toBeNull();
    expect(
      apiErrorMessage(
        fault("oidc_unavailable", 502, { request_id: "0123456789abcdef" }),
      ),
    ).toBe(errorMessage("oidc_unavailable"));
  });
});

describe("field messages without API names (GEL-216)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  const internalWords = /Cursor|Anzahl|Count|Nutzer|User|Eingabe|Input/;

  it("says what failed for fields no form shows", () => {
    const de = [
      fieldMessage("before", "invalid"),
      fieldMessage("after", "too_long"),
      fieldMessage("limit", "invalid"),
      fieldMessage("offset", "invalid"),
      fieldMessage("filter", "invalid"),
      fieldMessage("user_id", "required"),
      fieldMessage("nonsense", "invalid"),
      fieldMessage("through", "invalid"),
      fieldMessage("page", "invalid"),
    ];
    expect(de).toEqual([
      "Diese Liste konnte nicht geladen werden.",
      "Diese Liste konnte nicht geladen werden.",
      "Diese Liste konnte nicht geladen werden.",
      "Diese Liste konnte nicht geladen werden.",
      "Diese Liste konnte nicht geladen werden.",
      "Diese Person wurde nicht gefunden.",
      "Die Anfrage war ungültig.",
      "Die Anfrage war ungültig.",
      "Die Anfrage war ungültig.",
    ]);
    setLocale("en", { persist: false });
    const en = [
      fieldMessage("before", "invalid"),
      fieldMessage("limit", "invalid"),
      fieldMessage("user_id", "required"),
      fieldMessage("nonsense", "invalid"),
    ];
    expect(en).toEqual([
      "This list could not be loaded.",
      "This list could not be loaded.",
      "This person could not be found.",
      "The request was not valid.",
    ]);
    for (const text of [...de, ...en]) expect(text).not.toMatch(internalWords);
  });

  it("puts the label first, so a plural label reads as well", () => {
    expect(fieldMessage("roles", "too_long")).toBe("Rollen: zu lang.");
    expect(fieldMessage("member_permissions", "required")).toBe(
      "Rechte: Angabe fehlt.",
    );
    expect(fieldMessage("name", "too_short")).toBe("Name: zu kurz.");
    expect(fieldMessage("color", "invalid")).toBe("Farbe: ungültige Angabe.");
    setLocale("en", { persist: false });
    expect(fieldMessage("roles", "too_long")).toBe("Roles: too long.");
    expect(fieldMessage("member_permissions", "required")).toBe(
      "Permissions: required.",
    );
    expect(fieldMessage("name", "too_short")).toBe("Name: too short.");
    expect(fieldMessage("color", "invalid")).toBe("Colour: not valid.");
  });

  it("names the fields forms show by the words the forms use", () => {
    expect(fieldMessage("message", "too_long")).toBe("Nachricht: zu lang.");
    expect(fieldMessage("text", "invalid")).toBe(
      "Nachricht: ungültige Angabe.",
    );
    expect(fieldMessage("details", "invalid")).toBe(
      "Details: ungültige Angabe.",
    );
    expect(fieldMessage("reason", "invalid")).toBe("Grund: ungültige Angabe.");
    expect(fieldMessage("description", "required")).toBe(
      "Beschreibung: Angabe fehlt.",
    );
    expect(fieldMessage("language", "invalid")).toBe(
      "Sprache: ungültige Angabe.",
    );
    expect(fieldMessage("note", "too_long")).toBe("Notiz: zu lang.");
    expect(fieldMessage("expires_in_days", "invalid")).toBe(
      "Gültig: ungültige Angabe.",
    );
    expect(fieldMessage("max_uses", "invalid")).toBe(
      "Wie oft nutzbar: ungültige Angabe.",
    );
    expect(fieldMessage("expires_in_hours", "invalid")).toBe(
      "Läuft ab nach: ungültige Angabe.",
    );
    setLocale("en", { persist: false });
    expect(fieldMessage("details", "too_long")).toBe("Details: too long.");
    expect(fieldMessage("max_uses", "invalid")).toBe(
      "How many uses: not valid.",
    );
    expect(fieldMessage("expires_in_days", "invalid")).toBe(
      "Valid for: not valid.",
    );
  });

  it("keeps the sentences of pairs that have their own", () => {
    expect(fieldMessage("password", "too_short")).toBe("Mindestens 8 Zeichen.");
    expect(fieldMessage("email", "invalid")).not.toMatch(/^E-Mail-Adresse:/);
    expect(fieldMessage("invitation", "required")).toBe(
      "Zum Registrieren brauchst du eine Einladung.",
    );
  });
});

it("says an empty file is empty, not that a field is missing", () => {
  expect(fieldMessage("size", "required")).toBe("Die Datei ist leer.");
});

describe("role hierarchy refusals (GEL-317)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("says what the server refused, in German and English", () => {
    expect(errorMessage("role_hierarchy")).toBe(
      "Das geht nur bei Rollen und Mitgliedern unter deiner höchsten Rolle.",
    );
    expect(errorMessage("permission_not_held")).toBe(
      "Du kannst nur Rechte vergeben, die du selbst hast.",
    );
    expect(errorMessage("own_manage_server")).toBe(
      "Du kannst dir „Server verwalten“ nicht selbst wegnehmen.",
    );
    expect(errorMessage("administrator_owner_only")).toBe(
      "Nur der Inhaber kann „Administrator“ vergeben oder wegnehmen.",
    );
    setLocale("en", { persist: false });
    expect(errorMessage("role_hierarchy")).toBe(
      "You can only do this for roles and members ranked below your highest role.",
    );
    expect(errorMessage("permission_not_held")).toBe(
      "You can only grant permissions you hold yourself.",
    );
    expect(errorMessage("own_manage_server")).toBe(
      "You cannot take “Manage server” away from yourself.",
    );
    expect(errorMessage("administrator_owner_only")).toBe(
      "Only the owner can grant or take away “Administrator”.",
    );
  });
});

describe("spam limits (GEL-154)", () => {
  afterEach(() => setLocale("de", { persist: false }));
  const overLimit = new ApiError(
    "too_many_mentions",
    422,
    "This server allows at most 20 mentions per message.",
    {},
    null,
    { error: "too_many_mentions", limit: 20 },
  );

  it("names the server's mention limit and a refused name", () => {
    expect(apiErrorMessage(overLimit)).toBe(
      "Dieser Server erlaubt höchstens 20 Erwähnungen pro Nachricht.",
    );
    expect(errorMessage("name_blocked")).toBe(
      "Dein Name ist auf diesem Server nicht erlaubt.",
    );
    setLocale("en", { persist: false });
    expect(apiErrorMessage(overLimit)).toBe(
      "This server allows at most 20 mentions per message.",
    );
    expect(errorMessage("name_blocked")).toBe(
      "Your name is not allowed on this server.",
    );
  });

  it("says what is wrong with the Safety fields", () => {
    expect(fieldMessage("mention_limit", "invalid")).toBe(
      "Gib eine Zahl von 5 bis 100 ein oder lass das Feld leer.",
    );
    expect(fieldMessage("blocked_name_words", "too_many")).toBe(
      "Höchstens 100 Wörter.",
    );
    expect(fieldMessage("blocked_name_words", "too_long")).toBe(
      "Ein Wort darf höchstens 32 Zeichen haben.",
    );
    expect(fieldMessage("blocked_name_words", "invalid")).toBe(
      "Ein Wort enthält Zeichen, die nicht erlaubt sind.",
    );
    // A role's name keeps its own limit.
    expect(fieldMessage("name", "too_many")).toBe(
      "Ein Server hat höchstens 50 Rollen.",
    );
  });
});
