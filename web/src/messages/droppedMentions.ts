// What an instance cap left out of a message that went out (GEL-154): the
// send or edit answer's `dropped_mentions`, as one notice.

import { notify } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import type { Message } from "./types.ts";

const NOTICE = {
  named: "send.droppedNamed",
  everyone: "send.droppedEveryone",
} as const;

const known = (kind: string): kind is keyof typeof NOTICE =>
  Object.hasOwn(NOTICE, kind);

export function notifyDroppedMentions(
  message: Pick<Message, "dropped_mentions">,
): void {
  const notices = (message.dropped_mentions ?? [])
    .filter(known)
    .map((kind) => translate(chat, NOTICE[kind]));
  if (notices.length > 0) notify(notices.join(" "));
}
