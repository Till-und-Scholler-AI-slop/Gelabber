// Official messages from the operators of the instance (GEL-191). They
// arrive in a conversation of their own, "{instance} (Operator)", pinned
// above the direct messages. Its messages come from their own table, so no
// account can write one: nothing a person sends can carry its name, its
// badge or its page.

import { ApiError, api } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { dms } from "../i18n/catalogs/dms.ts";

/** The conversation's key where a conversation id is asked for: a
 * notification's tag, the conversation in front. The nil UUID, as the API's
 * push names it (`operator::messages::CONVERSATION`), so a push and the
 * page's own notification replace each other. No DM id is nil. */
export const OPERATOR_CONVERSATION = "00000000-0000-0000-0000-000000000000";

/** The conversation's page; also where its push leads. */
export const OPERATOR_PATH = "/d/operator";

export type OperatorMessage = {
  id: string;
  /** Markdown, as in messages. */
  content: string;
  created_at: string;
  read: boolean;
};

/** `GET /api/me/operator-messages`. */
export type OperatorInbox = {
  /** The instance's name: the host of its public address. */
  instance: string;
  /** Whom to write to instead: a `mailto:` or an `https:` link, as the
   * operators configured it; `null` when none is. */
  contact: string | null;
  unread: number;
  /** Oldest first, the latest 100. */
  messages: OperatorMessage[];
};

const NONE: OperatorInbox = {
  instance: "",
  contact: null,
  unread: 0,
  messages: [],
};

/** The inbox; a server before v0.20 has none and answers 404, which reads
 * as no messages (remove in v0.21). */
export async function getOperatorInbox(
  signal?: AbortSignal,
): Promise<OperatorInbox> {
  try {
    return await api<OperatorInbox>("/me/operator-messages", { signal });
  } catch (error) {
    if (error instanceof ApiError && error.status === 404) return NONE;
    throw error;
  }
}

/** Marks every official message read; the other devices hear `om`. */
export const markOperatorMessagesRead = () =>
  api<null>("/me/operator-messages/read", { method: "PUT" });

/** "gelabber.example (Operator)": the conversation's name everywhere. */
export const operatorTitle = (instance: string) =>
  translate(dms, "operator.title", { instance });

/** The way to answer: a mail, or the operators' contact page. */
export type OperatorContact = { kind: "email" | "web"; href: string };

/** The contact as a link, or `null` when it is none the page may open. */
export function operatorContact(
  contact: string | null,
): OperatorContact | null {
  const value = contact?.trim() ?? "";
  if (/^mailto:\S/i.test(value)) return { kind: "email", href: value };
  if (/^https:\/\/\S/i.test(value)) return { kind: "web", href: value };
  return null;
}

/** A new message as the frame `om` carries it. */
export type ArrivedMessage = Pick<
  OperatorMessage,
  "id" | "content" | "created_at"
>;

/** The `m` of an `om` frame, or `null` when it carries none this client
 * can show. */
export function arrivedMessage(value: unknown): ArrivedMessage | null {
  if (value === null || typeof value !== "object") return null;
  const { id, content, created_at } = value as Record<string, unknown>;
  if (
    typeof id !== "string" ||
    typeof content !== "string" ||
    typeof created_at !== "string" ||
    Number.isNaN(Date.parse(created_at))
  )
    return null;
  return { id, content, created_at };
}
