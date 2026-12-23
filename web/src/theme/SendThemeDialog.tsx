import { MutationObserver, useQueryClient } from "@tanstack/react-query";

import { useSession } from "../auth/session.ts";
import { ConversationPicker } from "../components/ConversationPicker.tsx";
import { Modal } from "../components/Modal.tsx";
import { notify, notifyError } from "../components/toasts.ts";
import { useT } from "../i18n/catalog.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { conversationTitle, type Conversation } from "../messages/forward.ts";
import { sendMessageOptions } from "../messages/queries.ts";
import type { ThemeDefinition } from "./model.ts";
import { themeName } from "./presets.ts";
import { themeFile } from "./themeFile.ts";

/** "Senden an …": sends `theme` as a file, with its name as the text. */
export function SendThemeDialog({
  theme,
  onClose,
}: {
  /** Null closes the dialog. */
  theme: ThemeDefinition | null;
  onClose: () => void;
}) {
  const t = useT(themes);
  const client = useQueryClient();
  const user = useSession((state) => state.user);
  const send = (theme: ThemeDefinition, to: Conversation) => {
    if (!user) return;
    onClose();
    const { id, name, avatar_url } = user;
    const failed = t("send.failed", { name: conversationTitle(to) });
    // Not the panel's own mutation: it goes on when the panel is left.
    new MutationObserver(
      client,
      sendMessageOptions(client, to.target.channelId, { id, name, avatar_url }),
    )
      .mutate({
        // A name with "@everyone" in it calls nobody.
        content: themeName(theme).replaceAll("@", "@\u200b"),
        files: [themeFile(theme)],
      })
      .then(
        () => notify(t("send.done", { name: conversationTitle(to) })),
        (error: unknown) => notifyError(error, failed),
      );
  };
  return (
    <Modal open={theme !== null} onClose={onClose} title={t("send.title")}>
      {theme ? (
        <ConversationPicker
          files
          textOnly={false}
          onPick={(to) => send(theme, to)}
        />
      ) : null}
    </Modal>
  );
}
