// The app's own addresses for a conversation, a message and an invite, and
// which links lead back into the app (GEL-310). The desktop app builds and
// reads the same shapes.

import { parseInvite } from "../servers/inviteCode.ts";
import { inlineRuns, parseMessage, type Inline } from "./markdown.ts";

export type Conversation =
  { serverId: string; channelId: string } | { dmId: string };

/** `/s/{server}/c/{channel}` or `/d/{dm}`. */
export function conversationPath(conversation: Conversation): string {
  return "dmId" in conversation
    ? `/d/${conversation.dmId}`
    : `/s/${conversation.serverId}/c/${conversation.channelId}`;
}

/** A link to copy: this instance's address of a conversation, or of one
 * message in it. */
export function shareLink(
  origin: string,
  path: string,
  messageId?: string,
): string {
  return messageId ? `${origin}${path}?m=${messageId}` : `${origin}${path}`;
}

/** This app's origin; none outside a browser. */
export function ownOrigin(): string | null {
  return globalThis.location?.origin ?? null;
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** `?m=` of a conversation's address: the message to open it at. */
export type ConversationSearch = { m?: string | undefined };

export function validateConversationSearch(
  search: Record<string, unknown>,
): ConversationSearch {
  // Set even when unknown: the router keeps the raw value otherwise.
  return {
    m:
      typeof search.m === "string" && UUID.test(search.m)
        ? search.m.toLowerCase()
        : undefined,
  };
}

/** First path segments the app answers itself; `/api`, uploads and the
 * rest stay ordinary links. */
const IN_APP = new Set([
  "s",
  "d",
  "invite",
  "template",
  "settings",
  "discover",
  "join-requests",
  "profile",
]);

export type AppLink = {
  /** Path, query and hash, for the router. */
  path: string;
  /** The code of an invite link. */
  invite: string | null;
};

/** A link to a page of this instance (`origin`), or null for any other. */
export function parseAppLink(href: string, origin: string): AppLink | null {
  let url: URL;
  try {
    url = new URL(href);
  } catch {
    return null;
  }
  if (url.origin !== new URL(origin).origin) return null;
  if (!IN_APP.has(url.pathname.split("/")[1] ?? "")) return null;
  const invite = parseInvite(url.pathname, origin);
  return {
    path: `${url.pathname}${url.search}${url.hash}`,
    invite: "code" in invite ? invite.code : null,
  };
}

/** A message shows a card for at most this many invites. */
export const MAX_INVITE_CARDS = 3;

/** The distinct invites to this instance a message links to, in order. A
 * link in a spoiler stays hidden. */
export function inviteCodesIn(content: string, origin: string): string[] {
  const codes = new Set<string>();
  const visit = (nodes: Inline[]) => {
    for (const node of nodes) {
      if (node.type === "link") {
        const code = parseAppLink(node.href, origin)?.invite;
        if (code) codes.add(code);
      } else if ("children" in node && node.type !== "spoiler")
        visit(node.children);
    }
  };
  for (const block of parseMessage(content)) inlineRuns(block).forEach(visit);
  return [...codes].slice(0, MAX_INVITE_CARDS);
}
