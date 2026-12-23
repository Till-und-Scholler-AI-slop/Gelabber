import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { ownOrigin, shareLink } from "../messages/appLinks.ts";
import { copyText } from "../servers/clipboard.ts";
import { notify, notifyError } from "./toasts.ts";

/** "Link kopieren", with a toast that says whether it worked. */
export async function copyAddress(address: string) {
  if (await copyText(address)) notify(translate(chat, "link.copied"));
  else notifyError(new Error(translate(chat, "link.copyFailed")));
}

/** The same for this instance's link to a conversation, or to one message
 * in it. */
export function copyLink(path: string, messageId?: string) {
  return copyAddress(shareLink(ownOrigin() ?? "", path, messageId));
}
