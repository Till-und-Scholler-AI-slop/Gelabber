import { useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { useDms } from "../dms/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { pwa } from "../i18n/catalogs/pwa.ts";
import { conversationTitle, type Conversation } from "../messages/forward.ts";
import { useServers } from "../servers/queries.ts";
import { NO_RECENT_PLACES, useRecentPlaces } from "../servers/recentPlaces.ts";
import { Picker, type PickerOption } from "./Picker.tsx";
import { EntryIcon } from "./QuickSwitcher.tsx";
import { rankEntries } from "./quickSwitch.ts";
import { useWritableConversations } from "./useWritableConversations.ts";

/** One conversation the user writes in, those opened last first. */
export function ConversationPicker({
  files,
  textOnly,
  hint,
  busy,
  onPick,
}: {
  /** What goes there (`useWritableConversations`). */
  files: boolean;
  textOnly: boolean;
  hint?: string;
  busy?: boolean;
  onPick: (to: Conversation) => void;
}) {
  const t = useT(pwa);
  const userId = useUserId();
  const [query, setQuery] = useState("");
  const conversations = useWritableConversations({ files, textOnly });
  const servers = useServers();
  const dms = useDms();
  const recent = useRecentPlaces((s) => s.byUser[userId] ?? NO_RECENT_PLACES);
  const opened = recent.flatMap(
    (id) => conversations.find(({ target }) => target.channelId === id) ?? [],
  );
  const options = rankEntries(
    [...new Set([...opened, ...conversations])],
    query,
  ).map((entry): PickerOption<Conversation> => ({
    id: entry.id,
    value: entry,
    label: conversationTitle(entry),
    detail: entry.detail,
    icon: <EntryIcon entry={entry} />,
  }));
  return (
    <Picker
      label={t("share.search")}
      placeholder={t("share.searchPlaceholder")}
      hint={hint}
      query={query}
      onQuery={setQuery}
      options={options}
      onPick={(option) => onPick(option.value)}
      busy={busy}
      empty={
        servers.isLoading || dms.isLoading
          ? t("share.loading")
          : query.trim()
            ? t("share.empty", { query: query.trim() })
            : t("share.none")
      }
    />
  );
}
