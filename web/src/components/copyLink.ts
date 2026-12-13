import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { ownOrigin, shareLink } from "../messages/appLinks.ts";
import { copyText } from "../servers/clipboard.ts";
import { notify, notifyError } from "./toasts.ts";

/** "Link kopieren": this instance's link to a conversation, or to one
 * message in it, with a toast that says whether it worked. */
export async function copyLink(path: string, messageId?: string) {
  if (await copyText(shareLink(ownOrigin() ?? "", path, messageId)))
    notify(translate(chat, "link.copied"));
  else notifyError(new Error(translate(chat, "link.copyFailed")));
}
