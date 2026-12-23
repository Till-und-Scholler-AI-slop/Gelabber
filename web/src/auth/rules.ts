// Client-side mirror of `backend/api/src/auth/validate.rs`, so obvious mistakes are
// shown inline before a round-trip. The server stays the authority; its
// field codes render through the same `fieldMessage` table, whose copy is in
// the `auth` catalog (`error.*`, `fieldLabel.*`, `fieldError.*`).

import type {
  ApiError,
  ApiErrorCode,
  FieldCode,
  FieldErrors,
} from "../api/client.ts";
import { isUploadedAvatar } from "./avatarUrl.ts";
import { translate } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import {
  formatDate,
  formatRelative,
  formatTime,
  formatWholeBytes,
} from "../i18n/format.ts";
import type { AttachmentLimits } from "../messages/rules.ts";
import type { PaletteColor } from "../servers/types.ts";
import {
  openStatusDraft,
  statusDraftOf,
  statusPatch,
  type StatusDraft,
} from "../profile/status.ts";
import {
  BOTS_MAX,
  WEBHOOKS_PER_CHANNEL,
  WEBHOOKS_PER_SERVER,
} from "../servers/rules.ts";
import { holdSentence } from "../servers/timeout.ts";
import { PasskeyPromptError } from "./passkeys.ts";
import { normaliseUsername, validateUsername } from "./username.ts";
import type {
  AvatarDecoration,
  CardFrame,
  NameFont,
  ProfileCard,
  ProfileEffect,
  ProfilePatch,
  User,
} from "./types.ts";
import { forums } from "../i18n/catalogs/forums.ts";

export const PASSWORD_MIN = 8;
export const PASSWORD_MAX = 128;
export const NAME_MAX = 64;
export const EMAIL_MAX = 254;
export const AVATAR_URL_MAX = 2048;
export const BIO_MAX = 300;
export const PRONOUNS_MAX = 40;
export const STATUS_TEXT_MAX = 80;
export const AVATAR_DECORATIONS = ["ring", "glow", "rainbow", "stars"] as const;

const chars = (value: string): number => Array.from(value).length;

export function validateEmail(raw: string): FieldCode | null {
  const value = raw.trim().toLowerCase();
  if (value.length === 0) return "required";
  if (chars(value) > EMAIL_MAX) return "too_long";
  const at = value.indexOf("@");
  if (at <= 0 || at !== value.lastIndexOf("@")) return "invalid";
  const domain = value.slice(at + 1);
  if (
    domain.length === 0 ||
    !domain.includes(".") ||
    domain.startsWith(".") ||
    domain.endsWith(".") ||
    /\s/.test(value)
  ) {
    return "invalid";
  }
  return null;
}

// RFC 5322 atext, plus any non-ASCII character as RFC 6531 allows.
const ATOM = /^(?:[A-Za-z0-9!#$%&'*+\-/=?^_`{|}~]|\P{ASCII})+$/u;
const LOCAL_PART_MAX_BYTES = 64;

/**
 * `validateEmail` for registration, mirroring the server's `new_email`:
 * one bare address, no display name (`a<x@y>`), quoted local part,
 * comment, or `%` in the domain. Sign-in keeps the lenient check.
 */
export function validateNewEmail(raw: string): FieldCode | null {
  const code = validateEmail(raw);
  if (code) return code;
  const value = raw.trim().toLowerCase();
  const at = value.indexOf("@");
  const local = value.slice(0, at);
  const domain = value.slice(at + 1);
  if (
    new TextEncoder().encode(local).length > LOCAL_PART_MAX_BYTES ||
    !local.split(".").every((atom) => ATOM.test(atom)) ||
    /[%"(),:;<>\\]/.test(domain)
  ) {
    return "invalid";
  }
  return null;
}

export function validatePassword(raw: string): FieldCode | null {
  const count = chars(raw);
  if (count === 0) return "required";
  if (count < PASSWORD_MIN) return "too_short";
  if (count > PASSWORD_MAX) return "too_long";
  return null;
}

export function validateName(raw: string): FieldCode | null {
  const value = raw.trim();
  if (value.length === 0) return "required";
  if (chars(value) > NAME_MAX) return "too_long";
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\u007f]/.test(value)) return "invalid";
  return null;
}

const UUID = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";

/**
 * The avatar link field once an immediate removal succeeded: the removed
 * picture goes (an upload or the saved link), a different link typed while
 * the removal ran stays, as an unsaved change.
 */
export function avatarFieldAfterRemoval(
  current: string,
  removed: string | null,
): string {
  const value = current.trim();
  return isUploadedAvatar(value) || value === (removed ?? "").trim()
    ? ""
    : current;
}

export function validateAvatarUrl(raw: string): FieldCode | null {
  const value = raw.trim();
  if (value.length === 0) return null;
  if (isUploadedAvatar(value)) return null;
  if (chars(value) > AVATAR_URL_MAX) return "too_long";
  // https only: an http image would be mixed content behind TLS.
  if (!/^https:\/\/[^\s/.?#]\S*$/i.test(value)) return "invalid";
  return null;
}

const UPLOADED_BANNER = new RegExp(
  `^/api/(?:banners|server-banners/${UUID})/${UUID}/${UUID}$`,
  "i",
);

/** A banner the API stores itself: the account's (`PUT /api/me/banner`), or
 * a member's in one server (GEL-94). */
export function isUploadedBanner(url: string | null | undefined): boolean {
  return url != null && UPLOADED_BANNER.test(url.trim());
}

/** Characters as the API counts them, after its `\r\n` → `\n` and trim. */
export function profileTextLength(raw: string): number {
  return chars(raw.replace(/\r\n/g, "\n").trim());
}

function validateOptionalText(
  raw: string,
  max: number,
  multiline: boolean,
): FieldCode | null {
  const value = raw.replace(/\r\n/g, "\n").trim();
  if (value.length === 0) return null;
  if (chars(value) > max) return "too_long";
  for (const char of value) {
    if (multiline && char === "\n") continue;
    if (isControl(char)) return "invalid";
  }
  return null;
}

/**
 * Rust's `char::is_control` (C0, DEL and C1) plus explicit bidi
 * embeddings, overrides and isolates, as the API's `optional_text`.
 */
function isControl(char: string): boolean {
  const code = char.codePointAt(0) ?? 0;
  return (
    code < 0x20 ||
    (code >= 0x7f && code <= 0x9f) ||
    (code >= 0x202a && code <= 0x202e) ||
    (code >= 0x2066 && code <= 0x2069)
  );
}

export const validateBio = (raw: string) =>
  validateOptionalText(raw, BIO_MAX, true);
export const validatePronouns = (raw: string) =>
  validateOptionalText(raw, PRONOUNS_MAX, false);
export const validateStatusText = (raw: string) =>
  validateOptionalText(raw, STATUS_TEXT_MAX, false);

/** `#rrggbb` or empty (unset). */
export function validateColor(raw: string): FieldCode | null {
  const value = raw.trim();
  if (value.length === 0) return null;
  return /^#[0-9a-f]{6}$/i.test(value) ? null : "invalid";
}

/** A stored color as a CSS value, or `null` for anything else. */
export function safeColor(value: string | null | undefined): string | null {
  return value != null && /^#[0-9a-f]{6}$/i.test(value) ? value : null;
}

/** The editable card fields as form strings ("" = unset), and the status,
 * whose text, emoji and end are saved together (GEL-111). */
export type CardForm = {
  bio: string;
  pronouns: string;
  status: StatusDraft;
  accent_color: string;
  banner_color: string;
  avatar_decoration: AvatarDecoration | "";
  profile_effect: ProfileEffect | "";
  card_frame: CardFrame | "";
  card_tinted: boolean;
  name_font: NameFont | "";
  name_color: PaletteColor | "";
};

/** A saved card; your own has the status's end. */
type SavedCard = ProfileCard & { status_until?: string | null };

const CARD_FIELDS = [
  "bio",
  "pronouns",
  "accent_color",
  "banner_color",
  "avatar_decoration",
  "profile_effect",
  "card_frame",
  "name_font",
  "name_color",
] as const;

/** The card's fields a check can refuse, by the API's names. */
type CardField = (typeof CARD_FIELDS)[number] | "status_text";

export function cardFormOf(card: SavedCard, now = new Date()): CardForm {
  return {
    bio: card.bio ?? "",
    pronouns: card.pronouns ?? "",
    status: statusDraftOf(card, now),
    accent_color: card.accent_color ?? "",
    banner_color: card.banner_color ?? "",
    avatar_decoration: card.avatar_decoration ?? "",
    profile_effect: card.profile_effect ?? "",
    card_frame: card.card_frame ?? "",
    card_tinted: card.card_tinted ?? false,
    name_font: card.name_font ?? "",
    name_color: card.name_color ?? "",
  };
}

function normalisedCardValue(
  field: (typeof CARD_FIELDS)[number],
  raw: string,
): string {
  const value = raw.replace(/\r\n/g, "\n").trim();
  return field === "accent_color" || field === "banner_color"
    ? value.toLowerCase()
    : value;
}

/**
 * The card fields that differ from the saved profile, as the API stores
 * them. Unchanged fields stay out of the PATCH.
 */
export function profileCardPatch(
  form: CardForm,
  saved: SavedCard,
  now = new Date(),
): ProfilePatch {
  const patch: ProfilePatch = statusPatch(form.status, saved, now);
  for (const field of CARD_FIELDS) {
    const value = normalisedCardValue(field, form[field]);
    if (value !== (saved[field] ?? "")) {
      Object.assign(patch, { [field]: value });
    }
  }
  if (form.card_tinted !== (saved.card_tinted ?? false))
    patch.card_tinted = form.card_tinted;
  return patch;
}

/**
 * The profile page's text fields: names and avatar link next to the card's.
 * The picture and banner images are not in it: they save at once.
 */
export type ProfileFields = CardForm & {
  name: string;
  username: string;
  avatar_url: string;
};

export function profileFieldsOf(user: User, now = new Date()): ProfileFields {
  return {
    ...cardFormOf(user, now),
    name: user.name,
    username: user.username,
    avatar_url: user.avatar_url ?? "",
  };
}

/** The fields edited on the profile page since it opened or last saved. */
export type ProfileEdits = Partial<ProfileFields>;

/** `edits` with nothing edited in `field`. */
export function withoutProfileEdit(
  edits: ProfileEdits,
  field: keyof ProfileFields,
): ProfileEdits {
  const others = { ...edits };
  delete others[field];
  return others;
}

/** `edits` with `value` in `field`; one put back to what is saved is no
 * edit any more. */
export function withProfileEdit<K extends keyof ProfileFields>(
  edits: ProfileEdits,
  field: K,
  value: ProfileFields[K],
  saved: User,
  now = new Date(),
): ProfileEdits {
  const unchanged =
    JSON.stringify(value) ===
    JSON.stringify(profileFieldsOf(saved, now)[field]);
  return unchanged
    ? withoutProfileEdit(edits, field)
    : { ...edits, [field]: value };
}

/**
 * The profile page's fields: the edits over the saved profile as it is
 * now. A field nobody edited follows a change made elsewhere, or the end
 * of the status, instead of undoing it with the next save (#218 review,
 * GEL-111).
 */
export function editedProfileFields(
  saved: User,
  edits: ProfileEdits,
  now = new Date(),
): ProfileFields {
  return {
    ...profileFieldsOf(saved, now),
    ...edits,
    status: openStatusDraft(edits.status, saved, now),
  };
}

/** The fields of the profile page that differ from the saved profile, an
 * upload included. Unchanged fields stay out. */
export function profilePatch(
  form: ProfileFields,
  saved: User,
  now = new Date(),
): ProfilePatch {
  const patch = profileCardPatch(form, saved, now);
  const name = form.name.trim();
  if (name !== saved.name) patch.name = name;
  const username = normaliseUsername(form.username);
  if (username !== saved.username) patch.username = username;
  const avatar = form.avatar_url.trim();
  if (avatar !== (saved.avatar_url ?? "")) patch.avatar_url = avatar;
  return patch;
}

/** Field codes for the profile page; empty when everything is acceptable. */
export function validateProfileFields(
  form: ProfileFields,
): Partial<Record<CardField | "name" | "username" | "avatar_url", FieldCode>> {
  const codes: Partial<
    Record<CardField | "name" | "username" | "avatar_url", FieldCode>
  > = validateCardForm(form);
  const name = validateName(form.name);
  if (name) codes.name = name;
  const username = validateUsername(form.username);
  if (username) codes.username = username;
  const avatar = validateAvatarUrl(form.avatar_url);
  if (avatar) codes.avatar_url = avatar;
  return codes;
}

/** Field codes for the card form; empty when everything is acceptable. What
 * is picked from a list is not checked: the form offers only what the server
 * takes, and a value of a newer server stays as it is. */
export function validateCardForm(
  form: CardForm,
): Partial<Record<CardField, FieldCode>> {
  const codes: Partial<Record<CardField, FieldCode>> = {};
  const checks: [CardField, FieldCode | null][] = [
    ["bio", validateBio(form.bio)],
    ["pronouns", validatePronouns(form.pronouns)],
    ["status_text", validateStatusText(form.status.text)],
    ["accent_color", validateColor(form.accent_color)],
    ["banner_color", validateColor(form.banner_color)],
  ];
  for (const [field, code] of checks) if (code) codes[field] = code;
  return codes;
}

type FieldName =
  | "tag_ids"
  | "email"
  | "password"
  | "current_password"
  | "name"
  | "username"
  | "avatar_url"
  | "bio"
  | "pronouns"
  | "status_text"
  | "status_emoji"
  | "status_until"
  | "accent_color"
  | "banner_color"
  | "banner_url"
  | "avatar_decoration"
  | "profile_effect"
  | "card_frame"
  | "card_tinted"
  | "name_font"
  | "name_color"
  | "kind"
  | "category_id"
  | "member_permissions"
  | "max_uses"
  | "expires_in_hours"
  | "content"
  | "message"
  | "text"
  | "details"
  | "reason"
  | "description"
  | "topic"
  | "welcome_text"
  | "rules_text"
  | "language"
  | "tag"
  | "request_prompt"
  | "tag_emoji"
  | "note"
  | "expires_in_days"
  | "filename"
  | "content_type"
  | "size"
  | "attachment_ids"
  | "gif"
  | "question"
  | "answers"
  | "duration_hours"
  | "q"
  | "token"
  | "color"
  | "color2"
  | "icon"
  | "permissions"
  | "roles"
  | "role_ids"
  | "invitation"
  | "code"
  | "blocked_name_words"
  | "title"
  | "starts_at"
  | "ends_at"
  | "channel_id";

type LabelKey = Extract<keyof typeof auth.de, `fieldLabel.${string}`>;

const FIELD_LABEL: Record<FieldName, LabelKey> = {
  email: "fieldLabel.email",
  password: "fieldLabel.password",
  current_password: "fieldLabel.currentPassword",
  name: "fieldLabel.name",
  username: "fieldLabel.username",
  avatar_url: "fieldLabel.avatarUrl",
  bio: "fieldLabel.bio",
  pronouns: "fieldLabel.pronouns",
  status_text: "fieldLabel.statusText",
  status_emoji: "fieldLabel.statusEmoji",
  status_until: "fieldLabel.statusUntil",
  accent_color: "fieldLabel.accentColor",
  banner_color: "fieldLabel.bannerColor",
  banner_url: "fieldLabel.bannerUrl",
  avatar_decoration: "fieldLabel.avatarDecoration",
  profile_effect: "fieldLabel.profileEffect",
  card_frame: "fieldLabel.cardFrame",
  card_tinted: "fieldLabel.cardTinted",
  name_font: "fieldLabel.nameFont",
  name_color: "fieldLabel.nameColor",
  kind: "fieldLabel.kind",
  category_id: "fieldLabel.categoryId",
  member_permissions: "fieldLabel.memberPermissions",
  max_uses: "fieldLabel.maxUses",
  expires_in_hours: "fieldLabel.expiresInHours",
  content: "fieldLabel.content",
  // A request to join (`message`) and feedback (`text`) say "Nachricht".
  message: "fieldLabel.content",
  text: "fieldLabel.content",
  details: "fieldLabel.details",
  reason: "fieldLabel.reason",
  description: "fieldLabel.description",
  topic: "fieldLabel.topic",
  tag_ids: "fieldLabel.tagIds",
  welcome_text: "fieldLabel.welcomeText",
  rules_text: "fieldLabel.rulesText",
  tag: "fieldLabel.tag",
  request_prompt: "fieldLabel.question",
  tag_emoji: "fieldLabel.tagEmoji",
  language: "fieldLabel.language",
  note: "fieldLabel.note",
  expires_in_days: "fieldLabel.expiresInDays",
  filename: "fieldLabel.filename",
  content_type: "fieldLabel.contentType",
  size: "fieldLabel.size",
  attachment_ids: "fieldLabel.attachmentIds",
  gif: "fieldLabel.gif",
  question: "fieldLabel.question",
  answers: "fieldLabel.answers",
  duration_hours: "fieldLabel.durationHours",
  q: "fieldLabel.q",
  token: "fieldLabel.token",
  color: "fieldLabel.color",
  color2: "fieldLabel.color2",
  icon: "fieldLabel.icon",
  permissions: "fieldLabel.memberPermissions",
  roles: "fieldLabel.roles",
  role_ids: "fieldLabel.roleIds",
  invitation: "fieldLabel.invitation",
  code: "fieldLabel.code",
  blocked_name_words: "fieldLabel.blockedNameWords",
  title: "fieldLabel.title",
  starts_at: "fieldLabel.startsAt",
  ends_at: "fieldLabel.endsAt",
  channel_id: "fieldLabel.channelId",
};

/** The paging and filter fields of the lists the API pages: no form shows
 * them, so their message says what failed instead (GEL-216). */
const LIST_FIELDS: ReadonlySet<string> = new Set([
  "before",
  "after",
  "limit",
  "offset",
  "filter",
]);

type LabelSentence = Extract<
  keyof typeof auth.de,
  | "fieldError.required"
  | "fieldError.tooShort"
  | "fieldError.tooLong"
  | "fieldError.invalid"
>;

/** "{label}: …" for a field a form shows; for any other field what
 * failed, never the API's name for it. */
function labelled(field: string, sentence: LabelSentence): string {
  if (LIST_FIELDS.has(field)) return translate(auth, "fieldError.list");
  if (field === "user_id") return translate(auth, "fieldError.person");
  const key = (FIELD_LABEL as Record<string, LabelKey | undefined>)[field];
  if (!key) return translate(auth, "fieldError.request");
  return translate(auth, sentence, { label: translate(auth, key) });
}

const USERNAME_ERROR = {
  required: "fieldError.usernameRequired",
  too_short: "fieldError.usernameTooShort",
  too_long: "fieldError.usernameTooLong",
  invalid: "fieldError.usernameInvalid",
  taken: "fieldError.usernameTaken",
  // Only a friend request looks one up.
  unknown: "fieldError.usernameUnknown",
} as const satisfies Partial<Record<FieldCode, keyof typeof auth.de>>;

/** Inline copy for a field code. Fields no form shows get a sentence
 * that names what failed. A file or message over the size limit names
 * `limits` when the caller knows the server's; a refusal from the server
 * itself does not say them (GEL-614). */
export function fieldMessage(
  field: string,
  code: FieldCode,
  limits?: AttachmentLimits,
): string {
  if (field === "username" && code in USERNAME_ERROR)
    return translate(auth, USERNAME_ERROR[code as keyof typeof USERNAME_ERROR]);
  switch (code) {
    case "required":
      // The minimum age's checkbox (GEL-251) was left empty.
      if (field === "age_confirmed")
        return translate(auth, "fieldError.ageUnconfirmed");
      // The API's `{"invitation":"required"}` (invitation_required).
      if (field === "invitation")
        return translate(auth, "error.invitationRequired");
      // A file of no bytes, not a form field left out.
      if (field === "size") return translate(auth, "fieldError.fileEmpty");
      return labelled(field, "fieldError.required");
    case "too_short":
      return field === "password"
        ? translate(auth, "fieldError.passwordTooShort", { min: PASSWORD_MIN })
        : labelled(field, "fieldError.tooShort");
    case "too_long":
      return field === "size"
        ? limits
          ? translate(auth, "fieldError.fileTooLarge", {
              max: formatWholeBytes(limits.file),
            })
          : translate(auth, "fieldError.fileTooLargeForServer")
        : field === "attachment_ids"
          ? translate(auth, "fieldError.tooManyFiles")
          : field.startsWith("attachment_ids.")
            ? translate(auth, "fieldError.tooManyPixels")
            : field === "blocked_name_words"
              ? translate(auth, "fieldError.wordTooLong")
              : labelled(field, "fieldError.tooLong");
    case "too_large":
      return limits
        ? translate(auth, "fieldError.tooLarge", {
            max: formatWholeBytes(limits.message),
          })
        : translate(auth, "fieldError.tooLargeForServer");
    case "mismatch":
      return translate(auth, "fieldError.mismatch");
    case "taken":
      // Only a role's name is taken by name; an address by email.
      return field === "name"
        ? translate(auth, "fieldError.roleNameTaken")
        : translate(auth, "fieldError.taken");
    case "too_many":
      return field === "blocked_name_words"
        ? translate(auth, "fieldError.tooManyWords")
        : field === "template"
          ? translate(auth, "fieldError.templateTooMany")
          : translate(auth, "fieldError.tooManyRoles");
    case "wrong":
      // A device's code is wrong, expired or approved already (GEL-266).
      if (field === "device_code")
        return translate(auth, "fieldError.deviceCodeWrong");
      return field === "code"
        ? translate(auth, "fieldError.codeWrong")
        : translate(auth, "fieldError.wrong");
    case "used":
      return translate(auth, "fieldError.codeUsed");
    case "stale":
      return translate(auth, "fieldError.stale");
    case "outdated":
      return translate(auth, "fieldError.rulesOutdated");
    case "exclusive":
      return translate(auth, "fieldError.exclusive");
    case "unavailable":
      return translate(auth, "fieldError.unavailable");
    case "not_editable":
      return translate(auth, "fieldError.notEditable");
    case "self":
      return translate(auth, "fieldError.self");
    case "not_member":
      return translate(auth, "fieldError.notMember");
    case "request_link":
      return translate(auth, "fieldError.requestLink");
    case "request_mention":
      return translate(auth, "fieldError.requestMention");
    case "request_text_only":
      return translate(auth, "fieldError.requestTextOnly");
    case "unknown":
      // Only a friend code is looked up by what was typed.
      return field === "code"
        ? translate(auth, "fieldError.friendCodeUnknown")
        : labelled(field, "fieldError.invalid");
    case "past":
      return field === "until"
        ? translate(auth, "fieldError.untilPast")
        : labelled(field, "fieldError.invalid");
    case "too_soon":
      if (field === "starts_at")
        return translate(servers, "events.startTooSoon");
      if (field === "ends_at") return translate(servers, "events.endTooSoon");
      return translate(chat, "schedule.tooSoon");
    case "too_late":
      if (field === "starts_at")
        return translate(servers, "events.startTooLate");
      if (field === "ends_at") return translate(servers, "events.endTooLate");
      return translate(
        chat,
        field === "remind_at" ? "bookmarks.tooLate" : "schedule.tooLate",
      );
    case "reserved":
      return translate(auth, "fieldError.nameReserved");
    case "too_common":
      return field === "password"
        ? translate(auth, "fieldError.passwordTooCommon")
        : labelled(field, "fieldError.invalid");
    case "count":
      return translate(auth, "fieldError.pollAnswers");
    case "ended":
      return translate(auth, "fieldError.pollEnded");
    case "not_forwardable":
      return translate(chat, "forward.refused");
    case "unchanged":
      return translate(auth, "fieldError.emailUnchanged");
    case "self_assignable":
      return translate(auth, "fieldError.roleSelfAssignable");
    case "permissions":
      return translate(auth, "fieldError.roleHasPermissions");
    case "limit":
      // Only a message's reactions have this limit: 20 different emoji.
      return field === "emoji"
        ? translate(auth, "fieldError.reactionLimit")
        : labelled(field, "fieldError.invalid");
    case "invalid":
      switch (field) {
        case "email":
          return translate(auth, "fieldError.emailInvalid");
        case "avatar_url":
          return translate(auth, "fieldError.avatarUrlInvalid");
        case "accent_color":
        case "banner_color":
          return translate(auth, "fieldError.colorInvalid");
        case "bio":
        case "pronouns":
        case "status_text":
          return field === "bio"
            ? translate(auth, "fieldError.bioInvalid")
            : translate(auth, "fieldError.lineInvalid");
        case "content_type":
          return translate(auth, "fieldError.contentTypeInvalid");
        case "role_ids":
          return translate(auth, "fieldError.roleIdsInvalid");
        case "invitation":
          return translate(auth, "error.invitationInvalid");
        case "code":
          return translate(auth, "fieldError.friendCodeInvalid");
        case "device_code":
          return translate(auth, "fieldError.deviceCodeInvalid");
        case "credential":
          return translate(auth, "fieldError.credentialInvalid");
        case "mention_limit":
          return translate(auth, "fieldError.mentionLimitInvalid");
        case "blocked_name_words":
          return translate(auth, "fieldError.wordInvalid");
        case "until":
          return translate(auth, "fieldError.untilInvalid");
        case "status_emoji":
          return translate(auth, "fieldError.statusEmojiInvalid");
        case "status_until":
          return translate(auth, "fieldError.statusUntilInvalid");
        case "template":
          return translate(auth, "fieldError.templateInvalid");
        default:
          return labelled(field, "fieldError.invalid");
      }
  }
}

/** Copy for a form-level error code, in the interface's language. */
export function errorMessage(code: ApiErrorCode): string {
  switch (code) {
    case "invalid_credentials":
      return translate(auth, "error.invalidCredentials");
    case "theme_conflict":
      return translate(auth, "error.themeConflict");
    case "email_taken":
      return translate(auth, "error.emailTaken");
    case "email_unverified":
      return translate(auth, "error.emailUnverified");
    case "token_invalid":
      return translate(auth, "error.tokenInvalid");
    case "unauthenticated":
      return translate(auth, "error.unauthenticated");
    case "csrf_invalid":
      return translate(auth, "error.csrfInvalid");
    case "insecure_transport":
      return translate(auth, "error.insecureTransport");
    case "forbidden":
      return translate(auth, "error.forbidden");
    case "not_found":
      return translate(auth, "error.notFound");
    case "invite_invalid":
      return translate(auth, "error.inviteInvalid");
    case "template_invalid":
      return translate(auth, "error.templateInvalid");
    case "banned":
      return translate(auth, "error.banned");
    case "rate_limited":
      return translate(auth, "error.rateLimited");
    case "quota_exceeded":
      return translate(auth, "error.quotaExceeded");
    case "upstream_unavailable":
      return translate(auth, "error.upstreamUnavailable");
    case "upstream_quota":
      return translate(auth, "error.upstreamQuota");
    case "validation_failed":
      return translate(auth, "error.validationFailed");
    case "timeout":
      return translate(auth, "error.timeout");
    case "network":
      return translate(auth, "error.network");
    case "bad_request":
    case "internal":
      return translate(auth, "error.internal");
    case "malformed_answer":
      return translate(auth, "error.malformedAnswer");
    case "invitation_required":
      return translate(auth, "error.invitationRequired");
    case "invitation_invalid":
      return translate(auth, "error.invitationInvalid");
    case "account_disabled":
      return translate(auth, "error.accountDisabled");
    case "account_deactivated":
      return translate(auth, "error.accountDeactivated");
    case "user_deactivated":
      return translate(auth, "error.userDeactivated");
    case "peer_deleted":
      return translate(auth, "error.peerDeleted");
    case "server_blocked":
      return translate(auth, "error.serverBlocked");
    case "oidc_unavailable":
      return translate(auth, "error.oidcUnavailable");
    case "oidc_email_unverified":
      return translate(auth, "error.oidcEmailUnverified");
    case "oidc_account_unverified":
      return translate(auth, "error.oidcAccountUnverified");
    case "identity_taken":
      return translate(auth, "error.identityTaken");
    case "password_required":
      return translate(auth, "error.passwordRequired");
    case "reauth_required":
      return translate(auth, "error.reauthRequired");
    case "two_factor_on":
      return translate(auth, "error.twoFactorOn");
    case "passkey_rejected":
      return translate(auth, "error.passkeyRejected");
    case "last_sign_in_method":
      return translate(auth, "error.lastSignInMethod");
    case "passkey_limit":
      return translate(auth, "error.passkeyLimit");
    case "oidc_wrong_origin":
      return translate(auth, "error.oidcWrongOrigin");
    case "session_changed":
      return translate(auth, "error.sessionChanged");
    case "join_request_required":
      return translate(auth, "error.joinRequestRequired");
    case "join_request_declined":
      return translate(auth, "error.joinRequestDeclined");
    case "join_requests_full":
      return translate(auth, "error.joinRequestsFull");
    case "already_member":
      return translate(auth, "error.alreadyMember");
    case "owns_servers":
      return translate(auth, "error.ownsServers");
    case "export_pending":
      return translate(auth, "error.exportPending");
    case "dm_not_allowed":
      return translate(auth, "error.dmNotAllowed");
    case "message_request_pending":
      return translate(auth, "error.messageRequestPending");
    case "message_request_limit":
      return translate(auth, "error.messageRequestLimit");
    case "already_friends":
      return translate(auth, "error.alreadyFriends");
    case "friend_request_declined":
      return translate(auth, "error.friendRequestDeclined");
    case "friend_requests_full":
      return translate(auth, "error.friendRequestsFull");
    case "username_change_limit":
      return translate(auth, "error.usernameChangeLimit");
    case "blocked":
      return translate(auth, "error.blocked");
    case "dm_closed":
      return translate(auth, "error.dmClosed");
    case "blocks_full":
      return translate(auth, "error.blocksFull");
    case "gif_favourites_full":
      return translate(auth, "error.gifFavouritesFull");
    case "whiteboard_full":
      return translate(servers, "whiteboard.full");
    case "scheduled_full":
      return translate(chat, "error.scheduledFull");
    case "pins_full":
      return translate(chat, "error.pinsFull");
    case "post_closed":
      return translate(forums, "error.postClosed");
    case "forum_tags_full":
      return translate(forums, "error.tagsFull");
    case "bookmarks_full":
      return translate(chat, "error.bookmarksFull");
    case "events_full":
      return translate(servers, "error.eventsFull");
    case "accounts_full":
      return translate(auth, "error.accountsFull");
    case "role_hierarchy":
      return translate(auth, "error.roleHierarchy");
    case "permission_not_held":
      return translate(auth, "error.permissionNotHeld");
    case "bots_full":
      return translate(auth, "error.botsFull", { max: BOTS_MAX });
    case "webhooks_full":
      return translate(auth, "error.webhooksFull", {
        channel: WEBHOOKS_PER_CHANNEL,
        server: WEBHOOKS_PER_SERVER,
      });
    case "own_manage_server":
      return translate(auth, "error.ownManageServer");
    case "administrator_owner_only":
      return translate(auth, "error.administratorOwnerOnly");
    case "too_many_mentions":
      return translate(auth, "error.mentionLimit");
    case "name_blocked":
      return translate(auth, "error.nameBlocked");
    case "timed_out":
      return translate(auth, "error.timedOut");
    case "waiting_period":
      return translate(auth, "error.waitingPeriod");
    case "rules_not_accepted":
      return holdSentence({ kind: "rules" });
    case "joins_paused":
      return translate(auth, "error.joinsPaused");
    case "dms_paused":
      return translate(auth, "error.dmsPaused");
    case "group_full":
      return translate(auth, "error.groupFull");
    case "call_unavailable":
      return translate(auth, "error.callUnavailable");
    case "call_over":
      return translate(auth, "error.callOver");
    case "group_member_refused":
      return translate(auth, "error.groupMemberRefused");
  }
}

/**
 * Why a provider sign-in came back without signing in: the
 * `?oidc_error=` of `/login`, `/register` and `/settings/security`.
 */
export const OIDC_ERRORS = [
  "cancelled",
  "expired",
  "failed",
  "email_unverified",
  "account_unverified",
  "identity_taken",
  "insecure_transport",
  "session_changed",
  "invitation_required",
  "invitation_invalid",
  "account_disabled",
  /** With `&provider=`: that provider's sign-in, to start again with
   * `restore` (GEL-287). */
  "account_deactivated",
] as const;

export type OidcError = (typeof OIDC_ERRORS)[number];

export function isOidcError(value: unknown): value is OidcError {
  return (OIDC_ERRORS as readonly unknown[]).includes(value);
}

/** Copy for an `oidc_error`, in the interface's language. */
export function oidcErrorMessage(code: OidcError): string {
  switch (code) {
    case "cancelled":
      return translate(auth, "oidc.error.cancelled");
    case "expired":
      return translate(auth, "oidc.error.expired");
    case "failed":
      return translate(auth, "oidc.error.failed");
    case "email_unverified":
      return errorMessage("oidc_email_unverified");
    case "account_unverified":
      return errorMessage("oidc_account_unverified");
    case "identity_taken":
    case "insecure_transport":
    case "session_changed":
    case "invitation_required":
    case "invitation_invalid":
    case "account_disabled":
    case "account_deactivated":
      return errorMessage(code);
  }
}

/** An error as `apiErrorMessage` reads it; `reference` and `body` are
 * `ApiError`'s. */
export type ErrorCopy = Pick<ApiError, "code" | "retryAfter"> & {
  /** The server's own sentence, shown for the codes whose sentence names
   * someone (`group_member_refused`). */
  message?: string;
  reference?: string | null;
  body?: ApiError["body"];
};

/**
 * The reference an error shows (GEL-216): its request's id, only where its
 * copy would be the generic text for a fault. A fault with a sentence of
 * its own (the GIF service, a sign-in provider) shows none. The text and
 * the copy button both ask this.
 */
export function shownReference(
  error: Pick<ErrorCopy, "code" | "reference">,
): string | null {
  return error.reference &&
    errorMessage(error.code) === errorMessage("internal")
    ? error.reference
    : null;
}

/** Why a `forbidden` keeps someone out of a voice channel: `reason` in an
 * API error's body, `r` in the gateway's `err` frame. */
export const CHANNEL_FULL = "channel_full";
const RULES_NOT_ACCEPTED = "rules_not_accepted";

/**
 * The copy of an API error, with what its body adds: a declined request to
 * join names the day from which the person may ask again, a declined
 * friend request when (GEL-265), a username changed too often when it may
 * change again (GEL-269), a message over the server's mention limit
 * that limit (GEL-154), a timeout its end (GEL-113), a new member's
 * waiting period how long it still runs (GEL-157), a voice channel that it
 * is full (GEL-158) or that the rules come first (GEL-160); a server fault
 * names its reference.
 */
export function apiErrorMessage(
  error: ErrorCopy,
  now: number = Date.now(),
): string {
  if (error.code === "join_request_declined" && error.retryAfter) {
    const date = formatDate(now + error.retryAfter * 1000);
    return translate(auth, "error.joinRequestDeclinedUntil", { date });
  }
  if (error.code === "friend_request_declined" && error.retryAfter) {
    return friendRequestAgain(error.retryAfter, now);
  }
  if (error.code === "username_change_limit" && error.retryAfter) {
    const when = relativeWait(error.retryAfter);
    return translate(auth, "error.usernameChangeLimitUntil", { when });
  }
  const limit = error.body?.limit;
  if (error.code === "too_many_mentions" && typeof limit === "number") {
    return translate(auth, "error.tooManyMentions", { limit });
  }
  const until = error.body?.until;
  if (error.code === "timed_out" && typeof until === "string") {
    return holdSentence({ kind: "timeout", until });
  }
  if (error.code === "waiting_period" && typeof until === "string") {
    return holdSentence({ kind: "waiting", until });
  }
  if (error.code === "forbidden" && error.body?.reason === CHANNEL_FULL) {
    return translate(auth, "error.channelFull");
  }
  if (error.code === "forbidden" && error.body?.reason === RULES_NOT_ACCEPTED) {
    return errorMessage("rules_not_accepted");
  }
  // "{Name} kann nicht hinzugefügt werden.", as the server says it (GEL-311).
  if (error.code === "group_member_refused" && error.message)
    return error.message;
  const reference = shownReference(error);
  if (reference) return translate(auth, "error.server", { reference });
  return errorMessage(error.code);
}

/** A wait of `seconds` in its largest unit, rounded up so it is never too
 * short: "in 40 Minuten", "in 5 Stunden", "in 3 Tagen". */
function relativeWait(seconds: number): string {
  const minutes = Math.ceil(seconds / 60);
  if (minutes < 60) return formatRelative(minutes, "minute");
  const hours = Math.ceil(minutes / 60);
  return hours < 24
    ? formatRelative(hours, "hour")
    : formatRelative(Math.ceil(hours / 24), "day");
}

/** When a declined friend request may be sent again, `wait` seconds from
 * `now`: "in 40 Minuten" within the hour, else "ab 18:30", the minute
 * rounded up so the time is never too early. */
function friendRequestAgain(wait: number, now: number): string {
  const minutes = Math.ceil(wait / 60);
  if (minutes < 60) {
    const when = formatRelative(minutes, "minute");
    return translate(auth, "error.friendRequestDeclinedIn", { when });
  }
  const at = Math.ceil((now + wait * 1000) / 60_000) * 60_000;
  return translate(auth, "error.friendRequestDeclinedFrom", {
    time: formatTime(at),
  });
}

/** Turns per-field codes into per-field messages. */
export function fieldMessages(fields: FieldErrors): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [field, code] of Object.entries(fields)) {
    if (code) out[field] = fieldMessage(field, code);
  }
  return out;
}

/** Copy for a passkey sign-in whose prompt was closed (GEL-262); `null`
 * for any other error, which the form shows as usual. */
export function passkeySignInFailure(error: unknown): string | null {
  return error instanceof PasskeyPromptError
    ? translate(auth, "passkey.cancelled")
    : null;
}
