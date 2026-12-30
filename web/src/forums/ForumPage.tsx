import type { ReactNode } from "react";

import { useUserId } from "../auth/scope.ts";
import { MemberPanelToggle } from "../components/MemberPanel.tsx";
import { useMentions } from "../components/mentionContext.ts";
import { NotificationBell } from "../components/NotificationSettingsDialog.tsx";
import { SearchField } from "../components/SearchField.tsx";
import { usePaneSearch } from "../components/usePaneSearch.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { useMuteClock } from "../messages/notificationSettings.ts";
import { isMuted } from "../messages/notifyLevel.ts";
import { MessageSearch } from "../messages/MessageSearch.tsx";
import { useReadState } from "../messages/readState.ts";
import { usePreview } from "../servers/preview.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { useServerSearch } from "../servers/useServerSearch.ts";
import { ForumList } from "./ForumList.tsx";
import { ForumNames } from "./ForumNames.tsx";
import "../components/chat.css";

type Props = {
  server: ServerDetail;
  forum: Channel;
  /** The header's: icon, name and guideline. */
  title: ReactNode;
  notice: ReactNode;
};

/** A forum: a channel's header, and its posts or what a search in them
 * finds. */
export function ForumPage(props: Props) {
  return (
    <ForumNames server={props.server} forum={props.forum}>
      <ForumPane {...props} />
    </ForumNames>
  );
}

function ForumPane({ server, forum, title, notice }: Props) {
  const t = useT(forums);
  const tChat = useT(chat);
  const gallery = forum.kind === "media";
  const userId = useUserId();
  const { members } = useMentions();
  const { data: rows } = useReadState();
  const now = useMuteClock();
  const elsewhere = useServerSearch(
    server,
    t(gallery ? "list.hereChannel" : "list.here"),
  );
  // The server's search shows what the previewed role may not see.
  const wide = usePreview(server.id) === null ? elsewhere : undefined;
  const search = usePaneSearch({
    channelId: forum.id,
    scope: `${userId}:${forum.id}`,
    wide,
    members,
  });
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="lr-channel-header">
        {title}
        <SearchField
          field={search.field}
          value={search.text}
          onChange={search.setText}
          onEnter={search.searchNow}
          people={search.people}
          onLeaveEmpty={search.onLeaveEmpty}
          label={
            search.searchesWide
              ? tChat("pane.searchLabelServer")
              : t(gallery ? "list.searchChannel" : "list.search")
          }
        />
        <NotificationBell
          target={{
            scope: "channel",
            id: forum.id,
            name: forum.name,
            serverId: server.id,
            forum: true,
          }}
          muted={isMuted(
            rows?.find((row) => row.channel_id === forum.id),
            now,
          )}
        />
        <MemberPanelToggle />
      </header>
      {notice}
      {search.searching ? (
        <div className="lr-search-pane flex min-h-0 flex-1 flex-col">
          <MessageSearch
            channelId={forum.id}
            forum
            text={search.searched}
            typed={search.text}
            onText={search.write}
            people={search.people}
            wide={wide}
            elsewhere={elsewhere}
            searchesWide={search.searchesWide}
            onScope={search.onScope}
            fold
            onClose={search.close}
            closeLabel={t("list.back")}
            // Every hit is in a post and opens there.
            renderMessage={() => null}
          />
        </div>
      ) : (
        <ForumList server={server} forum={forum} />
      )}
    </div>
  );
}
