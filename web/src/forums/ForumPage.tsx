import { useCallback, useRef, type ReactNode } from "react";

import { useUserId } from "../auth/scope.ts";
import { MemberPanelToggle } from "../components/MemberPanel.tsx";
import { useMentions } from "../components/mentionContext.ts";
import {
  ConversationMenu,
  type NameMenuOf,
} from "../components/ConversationName.tsx";
import { LookUpFrame } from "../components/LookUp.tsx";
import { LookUpButton } from "../components/LookUpButton.tsx";
import { closeLookUp, openLookUp } from "../components/memberPanelState.ts";
import { NameMenu } from "../components/messagePaneContext.ts";
import { useLookUpPlace } from "../components/useLookUpPlace.ts";
import { conversationPath } from "../messages/appLinks.ts";
import { usePaneSearch } from "../components/usePaneSearch.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { forums } from "../i18n/catalogs/forums.ts";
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
  const elsewhere = useServerSearch(
    server,
    t(gallery ? "list.hereChannel" : "list.here"),
  );
  // The server's search shows what the previewed role may not see.
  const wide = usePreview(server.id) === null ? elsewhere : undefined;
  const scope = `${userId}:${forum.id}`;
  const pane = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const { tab, beside, covers } = useLookUpPlace(scope, pane);
  const open = tab !== null;
  const search = usePaneSearch({
    channelId: forum.id,
    scope,
    wide,
    members,
    open,
    onOpen: () => openLookUp(scope, "all"),
  });
  const close = () => {
    closeLookUp(scope);
    search.setText("");
    requestAnimationFrame(() => toggle.current?.focus({ preventScroll: true }));
  };
  const nameMenu = useCallback<NameMenuOf>(
    ({ anchor, onClose }) => (
      <ConversationMenu
        target={{
          scope: "channel",
          id: forum.id,
          name: forum.name,
          serverId: server.id,
          forum: true,
        }}
        path={conversationPath({ serverId: server.id, channelId: forum.id })}
        anchor={anchor}
        onClose={onClose}
      />
    ),
    [forum.id, forum.name, server.id],
  );
  return (
    <div
      ref={pane}
      className="lr-message-pane flex min-h-0 flex-1"
      data-look-up={open ? (beside ? "beside" : "covers") : undefined}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.defaultPrevented || !open) return;
        event.preventDefault();
        close();
      }}
    >
      <div className="lr-message-pane__chat" inert={covers}>
        <header className="lr-channel-header">
          <NameMenu.Provider value={nameMenu}>{title}</NameMenu.Provider>
          <LookUpButton
            ref={toggle}
            open={open}
            onClick={() =>
              open ? close() : (openLookUp(scope, "all"), search.focus())
            }
          />
          <MemberPanelToggle />
        </header>
        {notice}
        <ForumList server={server} forum={forum} />
      </div>
      {open ? (
        <LookUpFrame
          search={search}
          searchLabel={
            search.searchesWide
              ? tChat("pane.searchLabelServer")
              : t(gallery ? "list.searchChannel" : "list.search")
          }
          wide={wide}
          elsewhere={elsewhere}
          beside={beside}
          onClose={close}
          channelId={forum.id}
          forum
          fold
          // Every hit is in a post and opens there.
          onJump={close}
        />
      ) : null}
    </div>
  );
}
