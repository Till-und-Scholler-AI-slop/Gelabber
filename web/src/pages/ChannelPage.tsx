// `/s/$serverId/c/$channelId`: header, virtualised messages, members.

import { useParams } from "@tanstack/react-router";
import { useEffect, useMemo, useState, type ReactNode } from "react";

import { useUserId } from "../auth/scope.ts";
import { LockIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { ContentNotice } from "../components/ContentNotice.tsx";
import { NoAccess } from "../components/NoAccess.tsx";
import { MemberPanel, MemberPanelToggle } from "../components/MemberPanel.tsx";
import { ChannelTopicLine } from "../components/ChannelTopic.tsx";
import { ConversationName } from "../components/ConversationName.tsx";
import "../components/chat.css";
import { Redirect } from "../components/Redirect.tsx";
import { InServer } from "../people/InServer.tsx";
import { RingButton } from "../voice/RingButton.tsx";
import { VoiceChatFrame } from "../components/VoiceChat.tsx";
import { useVoiceChatLink } from "../components/useVoiceChatLink.ts";
import { MainSkeleton, SkeletonRows } from "../components/ui/Skeleton.tsx";
import { useT } from "../i18n/catalog.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { VoiceRoomPart } from "../voice/voiceRoomPart.ts";
import { LiveHint } from "../voice/LiveHint.tsx";
import { useRingLink } from "../voice/useRingLink.ts";
import { isUuid } from "../lib/uuid.ts";
import { useSearchRequest } from "../messages/searchRequest.ts";
import { peekMessageJump, useMessageJump } from "../messages/messageJump.ts";
import { usePreloadMessages } from "../messages/queries.ts";
import { channelPlace, usePlaceTitle } from "../messages/unreadIndicators.ts";
import { contentNotice } from "../servers/contentWarning.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import { isPendingId, useOpenServer } from "../servers/queries.ts";
import { channelOrder } from "../servers/rows.ts";
import { membersWhoSee } from "../servers/roles.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { TextChat } from "./TextChat.tsx";
import { usePost } from "../forums/queries.ts";
import { ForumPage } from "../forums/ForumPage.tsx";
import { PostPage } from "../forums/PostPage.tsx";
import { postName } from "../forums/postName.ts";
import { ChannelIcon } from "../components/ChannelIcon.tsx";
import { ApiError } from "../api/client.ts";
import { holdsPosts } from "../servers/holdsPosts.ts";

export function ChannelPage() {
  const { serverId, channelId } = useParams({
    from: "/workspace/s/$serverId/c/$channelId",
  });
  const {
    data: server,
    error,
    isFetching,
    refetch,
  } = useOpenServer(serverId, channelId);
  // The messages load beside the server, not after it; the pane then finds
  // them. The address may name a channel without any, which costs one read.
  usePreloadMessages(channelId, !server && !error && isUuid(channelId));
  const t = useT(servers);
  const tr = useT(rolesCatalog);
  const userId = useUserId();
  const remember = useLastChannel((s) => s.remember);
  const channel = server?.channels.find((c) => c.id === channelId);
  // An id the server's channels do not have may be a post's (GEL-272), unless
  // it was a channel until now.
  const [shown, setShown] = useState<string>();
  if (channel && shown !== channel.id) setShown(channel.id);
  const mayBePost =
    server !== undefined &&
    !channel &&
    shown !== channelId &&
    !isPendingId(channelId);
  const post = usePost(channelId, mayBePost);
  const forum = server?.channels.find((c) => c.id === post.data?.forum_id);
  // Going back to the server opens a post's forum.
  const place = channel ?? forum;
  // A post has its forum's content notice.
  const contentWarning =
    server && place ? contentNotice(server, place.id) : null;
  usePlaceTitle(
    server && place
      ? holdsPosts(place.kind)
        ? `${post.data && forum ? postName(forum.name, contentWarning ? "" : post.data.title) : place.name} · ${server.name}`
        : channelPlace(place.name, server.name)
      : null,
  );

  useEffect(() => {
    if (place && userId) remember(userId, serverId, place.id);
  }, [place, serverId, remember, userId]);

  const callId = place?.kind === "voice" ? place.id : undefined;
  const ring = useMemo(
    () =>
      callId === undefined ? null : (
        <RingButton serverId={serverId} channelId={callId} />
      ),
    [serverId, callId],
  );

  // It may be newer than what this device kept of the server.
  if (error && (!server || (server.saved && !channel)))
    return (
      <div className="p-6">
        <LoadError
          message={t("load.channel")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      </div>
    );
  if (!server) return <MainSkeleton kind="chat" />;
  if (contentWarning)
    return <ContentNotice server={server} notice={contentWarning} />;
  // Its people are not there yet for a forum, a post or a voice room.
  if (server.members_left_out && channel?.kind !== "text")
    return <MainSkeleton kind="chat" />;
  const inServer = (page: ReactNode, of: Channel) => (
    <InServer server={server}>
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {page}
        <MemberPanel
          server={server}
          // The same in every open channel: the panel stays as it is.
          channel={of.limited ? of : undefined}
          action={ring}
        />
      </div>
    </InServer>
  );
  if (!channel && post.data && forum)
    return inServer(
      <ChatColumn>
        <PostPage
          key={post.data.id}
          server={server}
          forum={forum}
          post={post.data}
          gone={isGone(post.error)}
        />
      </ChatColumn>,
      forum,
    );
  if (mayBePost && post.isPending) return <MainSkeleton kind="chat" />;
  if (mayBePost && post.error && !isGone(post.error))
    return (
      <div className="p-6">
        <LoadError
          message={t("load.channel")}
          pending={post.isFetching}
          onRetry={() => void post.refetch()}
        />
      </div>
    );
  if (!channel) {
    if (server.saved) return <MainSkeleton kind="chat" />;
    // Opened from a link to one of its messages: a channel this member does
    // not see, said so instead of moving on.
    if (peekMessageJump(channelId) !== null) return <NoAccess />;
    // Deleted, out of sight or never there: the first channel the user can
    // see takes its place, never an error.
    const first = channelOrder(server)[0];
    return first ? (
      <Redirect
        to="/s/$serverId/c/$channelId"
        params={{ serverId, channelId: first.id }}
      />
    ) : (
      <Redirect to="/s/$serverId" params={{ serverId }} />
    );
  }

  // On a phone the header is the only place that names the server.
  const name = (
    <div className="lr-channel-title">
      <span className="lr-channel-title-server">{server.name}</span>
      <span className="lr-channel-title-name">
        <ChannelIcon kind={channel.kind} size={18} />
        <h1>
          <ConversationName name={channel.name} />
        </h1>
        {channel.limited ? (
          <span
            className="lr-channel-title-lock"
            role="img"
            aria-label={tr("limitedLabel")}
          >
            <LockIcon size={14} />
          </span>
        ) : null}
      </span>
    </div>
  );
  const liveHint = <LiveHint server={server} />;
  // The room's header holds the call's facts: a voice channel's topic is in
  // its chat's header.
  const topic = channel.topic ? (
    <ChannelTopicLine
      key={channel.id}
      topic={channel.topic}
      guideline={holdsPosts(channel.kind)}
    />
  ) : null;
  const title = (
    <>
      {name}
      {topic}
    </>
  );

  return inServer(
    channel.kind === "voice" ? (
      <VoiceChannel
        key={channel.id}
        server={server}
        channel={channel}
        name={name}
        topic={topic}
        liveHint={liveHint}
      />
    ) : (
      <ChatColumn>
        {holdsPosts(channel.kind) ? (
          <ForumPage
            key={channel.id}
            server={server}
            forum={channel}
            title={title}
            notice={liveHint}
          />
        ) : (
          <TextChat
            server={server}
            channel={channel}
            title={title}
            notice={liveHint}
            actions={<MemberPanelToggle />}
          />
        )}
      </ChatColumn>
    ),
    channel,
  );
}

const isGone = (error: unknown) =>
  error instanceof ApiError && error.code === "not_found";

function ChatColumn({ children }: { children: ReactNode }) {
  return (
    <div className="lr-channel-content flex min-w-0 flex-1 flex-col overflow-hidden">
      <div className="relative min-h-0 flex-1">
        <div
          data-testid="message-pane"
          className="absolute inset-0 flex min-h-0 flex-col"
        >
          {children}
        </div>
      </div>
    </div>
  );
}

/** A voice channel: its stage, and its chat beside it (GEL-211). */
function VoiceChannel({
  server,
  channel,
  name,
  topic,
  liveHint,
}: {
  server: ServerDetail;
  channel: Channel;
  name: ReactNode;
  topic: ReactNode;
  liveHint: ReactNode;
}) {
  useVoiceChatLink(channel.id);
  useRingLink(server.id, channel.id, channel.name);
  const jumpWanted = useMessageJump(
    (state) => state.jump?.channelId === channel.id,
  );
  const searchWanted = useSearchRequest(
    (state) => state.request?.channelId === channel.id,
  );
  return (
    <VoiceChatFrame
      channelId={channel.id}
      channelName={channel.name}
      wanted={jumpWanted || searchWanted}
      stage={(toggle) => {
        const actions = (
          <>
            {toggle}
            <MemberPanelToggle
              count={
                (channel.limited
                  ? membersWhoSee(server, channel)
                  : server.members
                ).length
              }
            />
          </>
        );
        // The voice room's page before the room draws it: the plain header
        // over what loads, or over why it did not.
        const voiceFrame = (body: ReactNode) => (
          <>
            <header className="lr-channel-header">
              {name}
              <span className="lr-channel-header-spacer" />
              {actions}
            </header>
            {liveHint}
            <div className="min-h-0 flex-1 overflow-y-auto">{body}</div>
          </>
        );
        return (
          // The room draws the header: in the call it holds the duration
          // and "Ansicht".
          <VoiceRoomPart.Component
            server={server}
            channelId={channel.id}
            channelName={channel.name}
            title={name}
            hint={liveHint}
            actions={actions}
            fallback={voiceFrame(<SkeletonRows count={3} avatars />)}
            failedFrame={voiceFrame}
          />
        );
      }}
      chat={(actions, title) => (
        <TextChat
          server={server}
          channel={channel}
          title={
            <>
              {title}
              {topic}
            </>
          }
          notice={null}
          actions={actions}
        />
      )}
    />
  );
}
