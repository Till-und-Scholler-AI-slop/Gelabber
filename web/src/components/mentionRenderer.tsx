// Mentions inside markdown text (`MessageContent`, issue #241), as a
// renderer for its mention parts.
import { useMemo, type ReactNode } from "react";

import type {
  MentionPart,
  MentionRenderer,
} from "../messages/MessageContent.tsx";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import {
  splitMentions,
  type MentionMember,
  type MentionRole,
} from "../messages/mentions.ts";
import { useMentions } from "./mentionContext.ts";
import { RoleMention } from "./RoleMention.tsx";

/** What the server stored for a message: `@everyone` / `@here` without
 * the right (or over the limit) went out as plain text, and so did a role
 * the author may not mention (GEL-107). */
export interface MessagePing {
  everyone: boolean;
  mentions: readonly string[];
  /** The roles mentioned with effect. */
  roles: readonly string[];
}

/** What a stored message pinged, for `mentionRenderer`. */
export function messagePing(message: {
  mentions?: string[];
  mention_everyone?: boolean;
  mention_roles?: string[];
}): MessagePing {
  return {
    everyone: message.mention_everyone === true,
    mentions: message.mentions ?? [],
    roles: message.mention_roles ?? [],
  };
}

/** Draws the mentions of markdown text (`MessageContent`): names for
 * tokens, `@everyone` / `@here` highlighted only where `ping` shows they
 * reached someone, a role as a chip in its colour only where it did. */
export function mentionRenderer(
  members: readonly MentionMember[],
  roles: readonly MentionRole[],
  me: string | undefined,
  content: string,
  ping?: MessagePing,
): MentionRenderer {
  const names = new Map(members.map((m) => [m.id.toLowerCase(), m.name]));
  const roleById = new Map(roles.map((r) => [r.id.toLowerCase(), r]));
  const pinged = new Set(ping?.roles.map((id) => id.toLowerCase()));
  // Reached by name or by a role, not by `@here`.
  const reachedOtherwise = new Set(
    splitMentions(content, members).flatMap((part) =>
      part.kind === "user" ? [part.id] : [],
    ),
  );
  for (const id of pinged)
    for (const holder of roleById.get(id)?.holders ?? [])
      reachedOtherwise.add(holder.toLowerCase());
  // `@here` is stored as the users it reached, beyond the named ones.
  const hereReached =
    !!ping &&
    (ping.everyone ||
      ping.mentions.some((id) => !reachedOtherwise.has(id.toLowerCase())));
  const mentionsMe = !!ping?.mentions.some((id) => id === me);
  return (part: MentionPart, interactive: boolean): ReactNode => {
    if (part.type === "everyone" && !ping?.everyone) return "@everyone";
    if (part.type === "here" && !hereReached) return "@here";
    if (part.type === "role") {
      const role = roleById.get(part.roleId);
      if (!role) return `@${translate(chat, "mention.unknownRole")}`;
      if (!pinged.has(part.roleId)) return `@${role.name}`;
      const own = !!me && role.holders.includes(me) && mentionsMe;
      return <RoleMention role={role} own={own} interactive={interactive} />;
    }
    // A user token is "me" only where the server kept it as a mention.
    const own =
      part.type === "mention"
        ? part.userId === me && (!ping || ping.everyone || mentionsMe)
        : !!ping?.everyone || mentionsMe;
    const label =
      part.type === "mention"
        ? `@${names.get(part.userId) ?? translate(chat, "mention.unknown")}`
        : `@${part.type}`;
    return (
      <span
        className={`lr-mention ${own ? "is-me" : ""}`}
        title={
          part.type === "here"
            ? translate(chat, "mention.hereReached")
            : undefined
        }
      >
        {label}
      </span>
    );
  };
}

/** `mentionRenderer` for one stored message of the pane. */
export function useMentionRenderer(message: {
  content: string;
  mentions?: string[];
  mention_everyone?: boolean;
  mention_roles?: string[];
}): MentionRenderer {
  const { members, roles, me } = useMentions();
  const { content, mentions, mention_everyone, mention_roles } = message;
  // The renderer's words are in the language it was made in.
  const locale = useCurrentLocale();
  return useMemo(
    () =>
      mentionRenderer(
        members,
        roles,
        me,
        content,
        messagePing({ mentions, mention_everyone, mention_roles }),
      ),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `locale` remakes it
    [
      members,
      roles,
      me,
      content,
      mentions,
      mention_everyone,
      mention_roles,
      locale,
    ],
  );
}
