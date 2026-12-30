// What an audit log entry (GEL-140) says: one sentence per action, from the
// table below, and a line per changed field. An action or field this client
// does not know, from a newer server, still reads as a sentence.

import { topicName } from "../discover/topics.ts";
import { translate, type Catalog, type ParamValue } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { formatList, formatUntil } from "../i18n/format.ts";
import { currentLocale, intlLocale } from "../i18n/locale.ts";
import { PERMISSIONS } from "./permissions.ts";
import type { AuditEntry, AuditKind, AuditValue } from "./types.ts";

type Key = keyof typeof serverSettings.de & string;
type FieldKey = Extract<
  Key,
  | `audit.field.${string}`
  | "adult.label"
  | "accent.label"
  | "afk.channelLabel"
  | "afk.timeLabel"
  | "welcome.label"
  | "welcomeText.label"
  | "rules.label"
  | "rules.requiredLabel"
>;
type SentenceKey = Extract<Key, `audit.action.${string}`>;

/** The kinds in the order the filter offers them. */
export const AUDIT_KINDS = [
  "member",
  "role",
  "category",
  "channel",
  "invite",
  "server",
  "message",
] as const satisfies readonly AuditKind[];

/** How a field's change reads. `value`: "old → new"; `set`: what was added
 * and removed; `permissions`: the same with the permissions' labels;
 * `order`: the new order; `changed`: only that it changed, for a field whose
 * content the log leaves out. */
type Field = {
  label: FieldKey;
  show?: "set" | "permissions" | "order" | "changed";
  /** The words for a string value, such as a colour's name. */
  name?: (value: string) => string;
  /** The words for a number, such as "1 Stunde" for 60 minutes. */
  amount?: (value: number) => string;
};

type Action = {
  /** `{actor}`, and `{user}` and `{target}` where the action has them. */
  sentence: SentenceKey;
  /** In its place where what it is about has an empty name. */
  unnamed?: SentenceKey;
  /** Picks the sentence by the new values of the changes; the fields it
   * reads get no line of their own. */
  pick?: {
    fields: readonly string[];
    sentence: (next: (field: string) => AuditValue | undefined) => SentenceKey;
  };
  /** For an edit that only renamed: `{old}` and `{new}`. */
  renamed?: Extract<Key, `audit.renamed.${string}`>;
  /** Fields that read differently for this action. */
  fields?: Record<string, Field>;
  /** The field whose new value, a time, the sentence names as `{until}`;
   * it gets no line of its own. */
  until?: string;
};

const say = translate as (
  catalog: Catalog,
  key: Key,
  params?: Record<string, ParamValue>,
) => string;
const t = (key: Key, params?: Record<string, ParamValue>) =>
  say(serverSettings as Catalog, key, params);

const COLOR_NAMES = new Set(
  Object.keys(serverSettings.de)
    .filter((key) => key.startsWith("roles.colorName."))
    .map((key) => key.slice("roles.colorName.".length)),
);
const colorName = (color: string) =>
  COLOR_NAMES.has(color) ? t(`roles.colorName.${color}` as Key) : color;
/** A second colour or an icon (GEL-82): empty for none. */
const orNone = (name: (value: string) => string) => (value: string) =>
  value === "" ? t("audit.none") : name(value);

const JOIN_MODES: Record<string, Key> = {
  open: "directory.joinOpen",
  request: "directory.joinRequest",
};
const joinModeName = (mode: string) => {
  const key = Object.hasOwn(JOIN_MODES, mode) ? JOIN_MODES[mode] : undefined;
  return key ? t(key) : mode;
};

const PERMISSION_LABELS = new Map<string, Key>(
  PERMISSIONS.map((p) => [p.id, `permission.${p.key}.label` as Key]),
);
const permissionName = (permission: string) => {
  const key = PERMISSION_LABELS.get(permission);
  return key ? t(key) : permission;
};

/** "Deutsch" for a listing's language, else its code. */
const languageName = (code: string) => {
  if (code === "") return t("audit.none");
  try {
    return (
      new Intl.DisplayNames(intlLocale(currentLocale()), {
        type: "language",
      }).of(code) ?? code
    );
  } catch {
    // Not a language tag.
    return code;
  }
};

/** "Alle Nachrichten" for a server's default (GEL-203), else the value. */
const notifyLevelName = (level: string) =>
  level === "all" || level === "mentions"
    ? translate(notifications, `level.${level}`)
    : level;

/** "Hoch" for a voice channel's audio quality (GEL-158), else the value. */
const audioQualityName = (quality: string) =>
  quality === "standard" || quality === "high" || quality === "music"
    ? translate(servers, `channel.quality.${quality}`)
    : quality;

/** "Spoiler" for a channel's content warning (GEL-264), else the value. */
const contentWarningName = (warning: string) =>
  warning === "spoiler" || warning === "adult"
    ? translate(servers, `channel.warning.${warning}`)
    : warning;

/** "5 Minuten" for a choice the Safety section offers, else the number. */
const choiceName = (prefix: "safety.wait" | "safety.age") => (n: number) => {
  const key = `${prefix}${n}`;
  return Object.hasOwn(serverSettings.de, key) ? t(key as Key) : String(n);
};

/** "15 Minuten" for the server's time until AFK (GEL-198). */
const secondsAsMinutes = (seconds: number) =>
  t("afk.minutes", { minutes: seconds / 60 });

/** Every field an edit names, by its name in `changes`. */
const FIELDS: Record<string, Field> = {
  name: { label: "audit.field.name" },
  nickname: { label: "audit.field.nickname" },
  color: { label: "audit.field.color", name: colorName },
  color2: { label: "audit.field.color2", name: orNone(colorName) },
  icon: { label: "audit.field.icon", name: orNone((icon) => icon) },
  permissions: { label: "audit.field.permissions", show: "permissions" },
  hoist: { label: "audit.field.hoist" },
  mentionable: { label: "audit.field.mentionable" },
  self_assignable: { label: "audit.field.selfAssignable" },
  limited: { label: "audit.field.limited" },
  send_limited: { label: "audit.field.sendLimited" },
  roles: { label: "audit.field.roles", show: "set" },
  send_roles: { label: "audit.field.sendRoles", show: "set" },
  members: { label: "audit.field.members", show: "set" },
  // A forum's (GEL-272).
  tags: { label: "audit.field.tags", show: "set" },
  require_tag: { label: "audit.field.requireTag" },
  category: { label: "audit.field.category" },
  user_limit: { label: "audit.field.userLimit" },
  audio_quality: { label: "audit.field.audioQuality", name: audioQualityName },
  content_warning: {
    label: "audit.field.contentWarning",
    name: contentWarningName,
  },
  adult: { label: "adult.label" },
  accent: { label: "accent.label" },
  order: { label: "audit.field.order", show: "order" },
  listed: { label: "audit.field.listed" },
  description: {
    label: "audit.field.description",
    name: orNone((text) => text),
  },
  language: { label: "audit.field.language", name: languageName },
  topic: { label: "audit.field.topic", name: topicName },
  join_mode: { label: "audit.field.joinMode", name: joinModeName },
  join_approval: { label: "audit.field.joinApproval" },
  request_prompt: {
    label: "audit.field.requestPrompt",
    name: orNone((text) => text),
  },
  message_required: { label: "audit.field.messageRequired" },
  tag: { label: "audit.field.tag" },
  tag_emoji: { label: "audit.field.tagEmoji" },
  mention_limit: { label: "audit.field.mentionLimit" },
  blocked_name_words: { label: "audit.field.blockedNameWords", show: "set" },
  wait_minutes: {
    label: "audit.field.waitMinutes",
    amount: choiceName("safety.wait"),
  },
  min_account_age_days: {
    label: "audit.field.minAccountAgeDays",
    amount: choiceName("safety.age"),
  },
  default_notify_level: {
    label: "audit.field.defaultNotifyLevel",
    name: notifyLevelName,
  },
  afk_channel: { label: "afk.channelLabel" },
  afk_timeout_s: { label: "afk.timeLabel", amount: secondsAsMinutes },
  system_channel: { label: "welcome.label" },
  channel_topic: { label: "audit.field.topic", show: "changed" },
  welcome_text: { label: "welcomeText.label", show: "changed" },
  rules_text: { label: "rules.label", show: "changed" },
  rules_required: { label: "rules.requiredLabel" },
};

/** Each action the API writes (`backend/api/src/servers/audit.rs`). */
const ACTIONS: Record<string, Action> = {
  "member.kick": { sentence: "audit.action.member.kick" },
  "member.ban": { sentence: "audit.action.member.ban" },
  "member.unban": { sentence: "audit.action.member.unban" },
  "member.prune": { sentence: "audit.action.member.prune" },
  "member.timeout": {
    sentence: "audit.action.member.timeout",
    until: "timeout_until",
  },
  "member.timeout_lift": { sentence: "audit.action.member.timeoutLift" },
  "member.nickname_reset": { sentence: "audit.action.member.nicknameReset" },
  "member.voice_disconnect": {
    sentence: "audit.action.member.voiceDisconnect",
  },
  "member.voice_move": { sentence: "audit.action.member.voiceMove" },
  "member.voice_mute": { sentence: "audit.action.member.voiceMute" },
  "member.voice_unmute": { sentence: "audit.action.member.voiceUnmute" },
  "member.voice_deafen": { sentence: "audit.action.member.voiceDeafen" },
  "member.voice_undeafen": { sentence: "audit.action.member.voiceUndeafen" },
  "role.create": { sentence: "audit.action.role.create" },
  "role.update": {
    sentence: "audit.action.role.update",
    renamed: "audit.renamed.role",
  },
  "role.delete": { sentence: "audit.action.role.delete" },
  "role.reorder": { sentence: "audit.action.role.reorder" },
  "role.assign": { sentence: "audit.action.role.assign" },
  "role.unassign": { sentence: "audit.action.role.unassign" },
  "category.create": { sentence: "audit.action.category.create" },
  "category.update": {
    sentence: "audit.action.category.update",
    renamed: "audit.renamed.category",
  },
  "category.move": { sentence: "audit.action.category.move" },
  "category.sync": { sentence: "audit.action.category.sync" },
  "category.delete": { sentence: "audit.action.category.delete" },
  "channel.create": { sentence: "audit.action.channel.create" },
  "channel.update": {
    sentence: "audit.action.channel.update",
    renamed: "audit.renamed.channel",
  },
  "channel.move": { sentence: "audit.action.channel.move" },
  "channel.delete": { sentence: "audit.action.channel.delete" },
  "channel.post_delete": {
    sentence: "audit.action.channel.postDelete",
    unnamed: "audit.action.channel.postDeleteUntitled",
  },
  "invite.create": {
    sentence: "audit.action.invite.create",
    // The roles the link gives (GEL-127).
    fields: { roles: { label: "audit.field.inviteRoles", show: "set" } },
  },
  "invite.revoke": { sentence: "audit.action.invite.revoke" },
  "server.update": {
    sentence: "audit.action.server.update",
    renamed: "audit.renamed.server",
    // The permissions of the base role "Alle Mitglieder".
    fields: {
      permissions: {
        label: "audit.field.basePermissions",
        show: "permissions",
      },
    },
  },
  "server.icon": { sentence: "audit.action.server.icon" },
  "server.icon_remove": { sentence: "audit.action.server.iconRemove" },
  "server.banner": { sentence: "audit.action.server.banner" },
  "server.banner_remove": { sentence: "audit.action.server.bannerRemove" },
  "server.emoji_add": { sentence: "audit.action.server.emojiAdd" },
  "server.emoji_rename": {
    sentence: "audit.action.server.emojiRename",
    renamed: "audit.renamed.emoji",
  },
  "server.emoji_delete": { sentence: "audit.action.server.emojiDelete" },
  "server.transfer": { sentence: "audit.action.server.transfer" },
  "server.listing": { sentence: "audit.action.server.listing" },
  "server.whiteboard_clear": {
    sentence: "audit.action.server.whiteboardClear",
  },
  "server.safety": { sentence: "audit.action.server.safety" },
  "message.reaction_remove": {
    sentence: "audit.action.message.reactionRemove",
  },
  "message.reaction_clear": { sentence: "audit.action.message.reactionClear" },
  // A pause of joins (GEL-157): until when, and whether DMs too.
  "server.joins_pause": {
    sentence: "audit.action.server.joinsPause",
    until: "joins_paused_until",
    pick: {
      fields: ["dms_paused"],
      sentence: (next) => {
        const dms = next("dms_paused") === true;
        if (typeof next("joins_paused_until") === "string")
          return dms
            ? "audit.action.server.joinsPauseDms"
            : "audit.action.server.joinsPause";
        return dms
          ? "audit.action.server.joinsPauseOpenDms"
          : "audit.action.server.joinsPauseOpen";
      },
    },
  },
  "server.joins_resume": { sentence: "audit.action.server.joinsResume" },
  "server.rules_ask_again": { sentence: "audit.action.server.rulesAskAgain" },
  "server.bot_create": { sentence: "audit.action.server.botCreate" },
  "server.bot_update": {
    sentence: "audit.action.server.botUpdate",
    renamed: "audit.renamed.bot",
    fields: { avatar: { label: "audit.field.picture", show: "changed" } },
  },
  "server.bot_token": { sentence: "audit.action.server.botToken" },
  "server.bot_delete": { sentence: "audit.action.server.botDelete" },
  "server.webhook_create": { sentence: "audit.action.server.webhookCreate" },
  "server.webhook_update": {
    sentence: "audit.action.server.webhookUpdate",
    renamed: "audit.renamed.webhook",
    fields: {
      avatar: { label: "audit.field.picture", show: "changed" },
      allow_mentions: { label: "audit.field.allowMentions" },
    },
  },
  "server.webhook_token": { sentence: "audit.action.server.webhookToken" },
  "server.webhook_delete": { sentence: "audit.action.server.webhookDelete" },
  "server.template_create": { sentence: "audit.action.server.templateCreate" },
  "server.template_sync": { sentence: "audit.action.server.templateSync" },
  "server.template_delete": { sentence: "audit.action.server.templateDelete" },
};

/** A table's row; a name such as `constructor` is no row. */
const own = <T>(table: Record<string, T> | undefined, key: string) =>
  table && Object.hasOwn(table, key) ? table[key] : undefined;

/** The name of whom an entry names, or "Gelöschtes Konto". */
export function personName(person: AuditEntry["actor"]): string {
  return person?.name ?? t("audit.deleted");
}

function value(field: Field | undefined, raw: AuditValue): string {
  if (raw === null || raw === "") return t("audit.none");
  if (typeof raw === "boolean") return t(raw ? "audit.on" : "audit.off");
  if (typeof raw === "number") return field?.amount?.(raw) ?? String(raw);
  const name = field?.name ?? ((text: string) => text);
  return Array.isArray(raw) ? raw.map(name).join(", ") : name(raw);
}

function changeLine(
  name: string,
  field: Field | undefined,
  change: { old: AuditValue; new: AuditValue },
): string {
  const label = field ? t(field.label) : name;
  if (field?.show === "changed") return t("audit.changed", { label });
  const { old: before, new: after } = change;
  if (field?.show === "order" && Array.isArray(after))
    return t("audit.diff", { label, items: after.join(", ") });
  if (
    (field?.show === "set" || field?.show === "permissions") &&
    Array.isArray(before) &&
    Array.isArray(after)
  ) {
    const shown = field.show === "permissions" ? permissionName : String;
    const items = [
      ...after
        .filter((item) => !before.includes(item))
        .map((item) => t("audit.added", { name: shown(item) })),
      ...before
        .filter((item) => !after.includes(item))
        .map((item) => t("audit.removed", { name: shown(item) })),
    ];
    return t("audit.diff", { label, items: items.join(", ") });
  }
  return t("audit.change", {
    label,
    old: value(field, before),
    new: value(field, after),
  });
}

export type AuditText = {
  /** "Ada hat #allgemein in #chat umbenannt". */
  sentence: string;
  /** One line per changed field the sentence does not already say. */
  changes: string[];
};

/** Entries that follow each other and say the same of several people. */
export type AuditGroup = { entry: AuditEntry; users: AuditEntry["user"][] };

/** Puts the same action of one person on several others together, such as
 * giving five members a role: newest first, as the entries come. */
export function auditGroups(entries: readonly AuditEntry[]): AuditGroup[] {
  const groups: (AuditGroup & { key: string })[] = [];
  for (const entry of entries) {
    const key = JSON.stringify([
      new Date(entry.created_at).toDateString(),
      entry.actor,
      entry.action,
      entry.target,
      entry.changes,
      entry.reason,
    ]);
    const last = groups.at(-1);
    if (last && entry.user && last.entry.user && last.key === key) {
      if (!last.users.some((user) => user?.id === entry.user?.id))
        last.users.push(entry.user);
    } else groups.push({ entry, users: [entry.user], key });
  }
  return groups.map(({ entry, users }) => ({ entry, users }));
}

/** The sentence and change lines of an entry, in the interface's language;
 * `users` are all it says the same of. */
export function auditText(
  entry: AuditEntry,
  users: readonly AuditEntry["user"][] = [entry.user],
): AuditText {
  const action = own(ACTIONS, entry.action);
  const end = action?.until
    ? own(entry.changes ?? {}, action.until)?.new
    : undefined;
  const changes = Object.entries(entry.changes ?? {}).filter(
    ([name]) => name !== action?.until && !action?.pick?.fields.includes(name),
  );
  const actor = personName(entry.actor);
  const lines = () =>
    changes.map(([name, change]) =>
      changeLine(name, own(action?.fields, name) ?? own(FIELDS, name), change),
    );
  if (!action)
    return { sentence: t("audit.unknown", { actor }), changes: lines() };

  const [only] = changes;
  if (
    action.renamed &&
    changes.length === 1 &&
    only[0] === "name" &&
    typeof only[1].old === "string" &&
    typeof only[1].new === "string"
  )
    return {
      sentence: t(action.renamed, {
        actor,
        old: only[1].old,
        new: only[1].new,
      }),
      changes: [],
    };
  const sentence = action.pick
    ? action.pick.sentence((field) => own(entry.changes ?? {}, field)?.new)
    : (entry.target?.name === "" && action.unnamed) || action.sentence;
  return {
    sentence: t(sentence, {
      actor,
      user: formatList(users.map(personName)),
      target: entry.target?.name ?? t("audit.none"),
      until: typeof end === "string" ? formatUntil(end) : t("audit.none"),
    }),
    changes: lines(),
  };
}
