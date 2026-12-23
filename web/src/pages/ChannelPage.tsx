// `/s/$serverId/c/$channelId`: header, virtualised messages, members.
// Voice uses the own-protocol room, not LiveKit.

import { ServerEmojiContext } from "../components/serverEmojiContext.ts";
import { useNavigate, useParams } from "@tanstack/react-router";
import { useEffect, useMemo, useState, type ReactNode } from "react";

import { useUserId } from "../auth/scope.ts";
import {
  HashIcon,
  LinkIcon,
  LockIcon,
  PencilIcon,
  SpeakerIcon,
} from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { ContentNotice } from "../components/ContentNotice.tsx";
import { NoAccess } from "../components/NoAccess.tsx";
import { MemberPanel, MemberPanelToggle } from "../components/MemberPanel.tsx";
import { BanDialog } from "../components/MemberActions.tsx";
import {
  ChannelTopicDetails,
  ChannelTopicLine,
} from "../components/ChannelTopic.tsx";
import {
  AuthorFrames,
  AuthorStyles,
  BanAuthor,
  FlagsToModerators,
  OpenProfile,
  type KnownPerson,
} from "../components/messagePaneContext.ts";
import { DetailsTitle } from "../components/DetailsTitle.tsx";
import { MessagePane } from "../components/MessagePane.tsx";
import "../components/chat.css";
import { avatarFrames } from "../components/profileStyle.ts";
import { Redirect } from "../components/Redirect.tsx";
import { MemberProfileDialog } from "../components/MemberProfileDialog.tsx";
import { UserProfileDialog } from "../components/UserProfileDialog.tsx";
import { InServer } from "../people/InServer.tsx";
import { PanePersonPlace } from "../people/panePlace.ts";
import { ChannelDialog } from "../components/ServerDialogs.tsx";
import { TypingBar } from "../components/TypingBar.tsx";
import { VoiceChatFrame } from "../components/VoiceChat.tsx";
import { useVoiceChatLink } from "../components/useVoiceChatLink.ts";
import { Button } from "../components/ui/Button.tsx";
import { MainSkeleton, SkeletonRows } from "../components/ui/Skeleton.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { VoiceRoomPart } from "../voice/voiceRoomPart.ts";
import { LiveHint } from "../voice/LiveHint.tsx";
import { useRingLink } from "../voice/useRingLink.ts";
import { conversationPath } from "../messages/appLinks.ts";
import { channelOptions } from "../messages/channelLinks.ts";
import type { WideSearch } from "../messages/MessageSearch.tsx";
import { mentionRoles } from "../messages/mentions.ts";
import { useSearchRequest } from "../messages/searchRequest.ts";
import { peekMessageJump, useMessageJump } from "../messages/messageJump.ts";
import { ModeratesHere } from "../messages/spoilers.ts";
import { channelPlace, usePlaceTitle } from "../messages/unreadIndicators.ts";
import { nameStyle } from "../people/nameStyle.ts";
import { channelTag, chatHash } from "../servers/overview.ts";
import { channelStart, type ChannelStart } from "../servers/channelStart.ts";
import { contentNotice } from "../servers/contentWarning.ts";
import { promptInvite } from "../servers/invitePrompt.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import { usePreview } from "../servers/preview.ts";
import { can, mayPin } from "../servers/permissions.ts";
import { useServer } from "../servers/queries.ts";
import { membersWhoSee, onlyRolesNote, talksIn } from "../servers/roles.ts";
import { channelOrder } from "../servers/rows.ts";
import { holdSentence, useActiveHold } from "../servers/timeout.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { WhiteboardLink } from "../whiteboard/WhiteboardLink.tsx";
import { useTypingInput } from "../ws/useLive.ts";
import { memberPicture } from "../people/displayName.ts";

export function ChannelPage() {
  const { serverId, channelId } = useParams({
    from: "/workspace/s/$serverId/c/$channelId",
  });
  const { data: server, error, isFetching, refetch } = useServer(serverId);
  const t = useT(servers);
  const tr = useT(rolesCatalog);
  const userId = useUserId();
  const remember = useLastChannel((s) => s.remember);
  const channel = server?.channels.find((c) => c.id === channelId);
  usePlaceTitle(
    server && channel ? channelPlace(channel.name, server.name) : null,
  );

  useEffect(() => {
    if (channel && userId) remember(userId, serverId, channel.id);
  }, [channel, serverId, remember, userId]);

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

  const contentWarning = contentNotice(server, channel.id);
  if (contentWarning)
    return <ContentNotice server={server} notice={contentWarning} />;

  const Icon = channel.kind === "voice" ? SpeakerIcon : HashIcon;

  // On a phone the header is the only place that names the server.
  const name = (
    <div className="lr-channel-title">
      <span className="lr-channel-title-server">{server.name}</span>
      <span className="lr-channel-title-name">
        <Icon size={18} />
        <h1>
          <DetailsTitle name={channel.name} />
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
  const pill = <LiveHint server={server} variant="pill" />;
  // The room's header holds the call's facts: a voice channel's topic is in
  // its chat's header.
  const topic = channel.topic ? (
    <ChannelTopicLine key={channel.id} topic={channel.topic} />
  ) : null;
  const title = (
    <>
      {name}
      {topic}
      {pill}
    </>
  );

  return (
    <InServer server={server}>
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {channel.kind === "voice" ? (
          <VoiceChannel
            key={channel.id}
            server={server}
            channel={channel}
            name={name}
            topic={topic}
            pill={pill}
          />
        ) : (
          <div className="lr-channel-content flex min-w-0 flex-1 flex-col overflow-hidden">
            <div className="relative min-h-0 flex-1">
              <div
                data-testid="message-pane"
                className="absolute inset-0 flex min-h-0 flex-col"
              >
                <TextChat
                  server={server}
                  channel={channel}
                  title={title}
                  notice={<LiveHint server={server} />}
                  actions={<MemberPanelToggle />}
                />
              </div>
            </div>
          </div>
        )}
        <MemberPanel server={server} channel={channel} />
      </div>
    </InServer>
  );
}

/** A voice channel: its stage, and its chat beside it (GEL-211). */
function VoiceChannel({
  server,
  channel,
  name,
  topic,
  pill,
}: {
  server: ServerDetail;
  channel: Channel;
  name: ReactNode;
  topic: ReactNode;
  pill: ReactNode;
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
            <WhiteboardLink server={server} from={channel.id} />
            {toggle}
            <MemberPanelToggle />
          </>
        );
        // The voice room's page before the room draws it: the plain header
        // over what loads, or over why it did not.
        const voiceFrame = (body: ReactNode) => (
          <>
            <header className="lr-channel-header">
              {name}
              {pill}
              <span className="lr-channel-header-spacer" />
              {actions}
            </header>
            <div className="min-h-0 flex-1 overflow-y-auto">{body}</div>
          </>
        );
        return (
          // The room draws the header: in the call it holds the room's
          // facts, its view and Kino.
          <VoiceRoomPart.Component
            server={server}
            channelId={channel.id}
            channelName={channel.name}
            title={name}
            hint={pill}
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

function TextChat({
  server,
  channel,
  title,
  notice,
  actions,
}: {
  server: ServerDetail;
  channel: Channel;
  title: ReactNode;
  notice: ReactNode;
  actions: ReactNode;
}) {
  const voice = channel.kind === "voice";
  const userId = useUserId();
  const tr = useT(rolesCatalog);
  // A role preview (GEL-110) shows where the role would write, and sends
  // nothing.
  const preview = usePreview(server.id) !== null;
  // A text channel may let only some roles write (GEL-92); a voice
  // channel's list is who speaks, and its chat follows `send_messages`.
  const talk = voice ? null : talksIn(server, userId, channel);
  const held = can(server, "send_messages");
  const writes = held && (talk === null || talk.talks);
  // A timeout (GEL-113), rules not accepted yet (GEL-160) or a new member's
  // waiting period (GEL-157) holds back writing and reacting.
  const hold = useActiveHold(server);
  const readOnlyNote = hold
    ? holdSentence(hold)
    : held && talk && !talk.talks
      ? onlyRolesNote("write", talk.roles)
      : preview && writes
        ? tr("preview.composer")
        : undefined;
  const canWrite = writes && !preview && !hold;
  const typing = useTypingInput(server.id, channel.id, canWrite);
  const members = useMemo(
    () =>
      server.members.map((m) => ({
        id: m.user_id,
        name: m.name,
        username: m.username,
        avatar_url: memberPicture(m),
      })),
    [server.members],
  );
  // `@…` offers only who can read the channel; names in messages still
  // resolve against every member.
  const mentionable = useMemo(
    () =>
      membersWhoSee(server, channel).map((m) => ({
        id: m.user_id,
        name: m.name,
        username: m.username,
        avatar_url: memberPicture(m),
      })),
    [server, channel],
  );
  const roles = useMemo(() => mentionRoles(server), [server]);
  const channels = useMemo(() => channelOptions(server), [server]);
  // "Kanal bearbeiten" at the start opens the dialog the row menu opens.
  const [editing, setEditing] = useState(false);
  // "Konto sperren" on a former member's message (GEL-121).
  const [banning, setBanning] = useState<{ id: string; name: string } | null>(
    null,
  );
  // Someone who reacted (GEL-100), an author or someone mentioned
  // (GEL-313); `known` for someone who is no member.
  const [profile, setProfile] = useState<{
    id: string;
    known?: KnownPerson;
  } | null>(null);
  const openProfile = (id: string, known?: KnownPerson) =>
    setProfile({ id, known });
  const place = useMemo(
    () => ({
      surface: "server-channel" as const,
      server,
      mentionIn: canWrite ? channel.id : null,
    }),
    [server, canWrite, channel.id],
  );
  const leftServer =
    profile && !server.members.some((m) => m.user_id === profile.id)
      ? profile
      : null;
  const navigate = useNavigate();
  const wideSearch: WideSearch = {
    scope: { in: "server", serverId: server.id },
    place: (message) => {
      const of = server.channels.find((c) => c.id === message.channel_id);
      return of ? channelTag(of) : "";
    },
    hidden: (message) => contentNotice(server, message.channel_id) !== null,
    open: (message) =>
      void navigate({
        to: "/s/$serverId/c/$channelId",
        params: { serverId: server.id, channelId: message.channel_id },
        search: { m: message.id },
        hash: chatHash(
          server.channels.find((c) => c.id === message.channel_id),
        ),
      }),
  };
  const start = (empty: boolean) => (
    <ChannelStartLines
      start={channelStart(server, channel, empty)}
      onEdit={() => setEditing(true)}
      onInvite={() => {
        if (userId) promptInvite({ userId, id: server.id, name: server.name });
      }}
    />
  );
  // Author names take their style here (GEL-321, GEL-82).
  const authorStyles = useMemo(
    () => new Map(server.members.map((m) => [m.user_id, nameStyle(m, server)])),
    [server],
  );
  const authorFrames = useMemo(
    () => avatarFrames(server.members.map((m) => [m.user_id, m])),
    [server.members],
  );
  return (
    <AuthorStyles.Provider value={authorStyles}>
      <AuthorFrames.Provider value={authorFrames}>
        <FlagsToModerators.Provider value={true}>
          <BanAuthor.Provider
            value={can(server, "moderate_members") ? setBanning : null}
          >
            <ModeratesHere.Provider value={can(server, "manage_messages")}>
              <ServerEmojiContext.Provider value={server.emoji}>
                <OpenProfile.Provider value={openProfile}>
                  <PanePersonPlace.Provider value={place}>
                    <MessagePane
                      key={channel.id}
                      title={title}
                      notice={notice}
                      actions={actions}
                      channelId={channel.id}
                      channelName={channel.name}
                      about={
                        channel.topic ? (
                          <ChannelTopicDetails topic={channel.topic} />
                        ) : null
                      }
                      path={conversationPath({
                        serverId: server.id,
                        channelId: channel.id,
                      })}
                      voice={voice}
                      canSend={canWrite}
                      readOnlyNote={readOnlyNote}
                      preview={preview ? { writes } : undefined}
                      canReact={
                        !preview && !hold && can(server, "add_reactions")
                      }
                      canSendFiles={
                        !preview && !hold && can(server, "send_files")
                      }
                      canModerate={can(server, "manage_messages")}
                      canPin={!preview && mayPin(server)}
                      canMentionEveryone={can(server, "mention_everyone")}
                      members={members}
                      mentionable={mentionable}
                      roles={roles}
                      channels={channels}
                      notify={{
                        scope: "channel",
                        id: channel.id,
                        name: voice ? channel.name : `#${channel.name}`,
                        serverId: server.id,
                      }}
                      start={start}
                      wideSearch={preview ? undefined : wideSearch}
                      footer={
                        <TypingBar
                          channelId={channel.id}
                          members={server.members}
                        />
                      }
                      onDraftChange={typing.onChange}
                      onDraftStop={typing.stop}
                    />
                  </PanePersonPlace.Provider>
                </OpenProfile.Provider>
              </ServerEmojiContext.Provider>
            </ModeratesHere.Provider>
          </BanAuthor.Provider>
        </FlagsToModerators.Provider>
        <ChannelDialog
          server={server}
          state={editing ? { mode: "edit", channel } : null}
          onClose={() => setEditing(false)}
        />
        <BanDialog
          serverId={server.id}
          target={banning}
          onClose={() => setBanning(null)}
        />
        <MemberProfileDialog
          server={server}
          memberId={profile?.id ?? null}
          onClose={() => setProfile(null)}
        />
        {leftServer?.known ? (
          <UserProfileDialog
            userId={leftServer.id}
            known={leftServer.known}
            open
            onClose={() => setProfile(null)}
          />
        ) : null}
      </AuthorFrames.Provider>
    </AuthorStyles.Provider>
  );
}

/** Under "Anfang des Kanals." (GEL-103): whom a limited channel is for,
 * and "Leute einladen" and "Kanal bearbeiten" for who may. */
function ChannelStartLines({
  start,
  onEdit,
  onInvite,
}: {
  start: ChannelStart;
  onEdit: () => void;
  onInvite: () => void;
}) {
  const t = useT(chat);
  return (
    <>
      {start.audience ? <p>{start.audience}</p> : null}
      {start.invite || start.edit ? (
        <div className="lr-history-start__actions">
          {start.invite ? (
            <Button size="sm" icon={<LinkIcon size={16} />} onClick={onInvite}>
              {t("start.invite")}
            </Button>
          ) : null}
          {start.edit ? (
            <Button size="sm" icon={<PencilIcon size={16} />} onClick={onEdit}>
              {t("start.edit")}
            </Button>
          ) : null}
        </div>
      ) : null}
    </>
  );
}
