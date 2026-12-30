// A server conversation's messages, with what its server allows there and shows
// of its people.
import { ServerEmojiContext } from "../components/serverEmojiContext.ts";
import { useMemo, useState, type ReactNode } from "react";

import { useUserId } from "../auth/scope.ts";
import { LinkIcon } from "../components/Icons.tsx";
import { BanDialog } from "../components/MemberActions.tsx";
import { ChannelTopicDetails } from "../components/ChannelTopic.tsx";
import {
  AuthorFrames,
  AuthorStyles,
  BanAuthor,
  CountsUnread,
  FilesAbove,
  FlagsToModerators,
  OpenProfile,
  type KnownPerson,
} from "../components/messagePaneContext.ts";
import { MessagePane } from "../components/MessagePane.tsx";
import "../components/chat.css";
import { avatarFrames } from "../components/profileStyle.ts";
import { MemberProfileDialog } from "../components/MemberProfileDialog.tsx";
import { UserProfileDialog } from "../components/UserProfileDialog.tsx";
import { PanePersonPlace } from "../people/panePlace.ts";
import { ChannelDialog } from "../components/ServerDialogs.tsx";
import { TypingBar } from "../components/TypingBar.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { conversationPath } from "../messages/appLinks.ts";
import { channelOptions } from "../messages/channelLinks.ts";
import { mentionMembers, mentionRoles } from "../messages/mentions.ts";
import { ModeratesHere } from "../messages/spoilers.ts";
import { nameStyle } from "../people/nameStyle.ts";
import { channelTag } from "../servers/overview.ts";
import { TopicText } from "../components/ChannelTopic.tsx";
import { startInvites } from "../servers/channelStart.ts";
import { promptInvite } from "../servers/invitePrompt.ts";
import { can, mayPin } from "../servers/permissions.ts";
import { membersWhoSee } from "../servers/roles.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { useTypingInput } from "../ws/useLive.ts";
import { useWriting } from "../servers/useWriting.ts";
import { useServerSearch } from "../servers/useServerSearch.ts";

/** The chat of a text or voice channel, or of a `post` of the forum `channel`,
 * whose rights and members are the forum's (GEL-272). */
export function TextChat({
  server,
  channel,
  title,
  notice,
  actions,
  post,
}: {
  server: ServerDetail;
  channel: Channel;
  title: ReactNode;
  notice: ReactNode;
  actions: ReactNode;
  post?: {
    id: string;
    title: string;
    /** Its message whose files `notice` shows. */
    filesAbove: string | null;
    following: boolean;
    /** "Dieser Beitrag", as where to search. */
    searchLabel: string;
    /** Where its messages begin. */
    begin: ReactNode;
    /** In place of the composer of a closed one. */
    closed: ReactNode;
  };
}) {
  const t = useT(chat);
  const voice = channel.kind === "voice";
  const userId = useUserId();
  const { canWrite, readOnlyNote, preview, writes, acts } = useWriting(
    server,
    channel,
  );
  const chatId = post?.id ?? channel.id;
  /** A closed post takes no new messages; one's own can still be edited. */
  const canSend = canWrite && !post?.closed;
  const typing = useTypingInput(server.id, chatId, canSend);
  const partial = server.members_left_out === true;
  const overdue = server.members_overdue === true;
  const members = useMemo(
    () => mentionMembers(server.members, partial, overdue),
    [server.members, partial, overdue],
  );
  // `@…` offers only who can read the channel; names in messages still
  // resolve against every member.
  const seeing = useMemo(
    () => membersWhoSee(server, channel),
    [server, channel],
  );
  const mentionable = useMemo(() => mentionMembers(seeing), [seeing]);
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
      mentionIn: canSend ? chatId : null,
    }),
    [server, canSend, chatId],
  );
  const leftServer =
    profile && !server.members.some((m) => m.user_id === profile.id)
      ? profile
      : null;
  const wideSearch = useServerSearch(server, post?.searchLabel);
  const menu = useMemo<readonly MenuEntry[]>(
    () =>
      acts && can(server, "manage_channels")
        ? [
            { kind: "separator" },
            {
              kind: "item",
              label: t("name.editChannel"),
              icon: "pencil",
              onSelect: () => setEditing(true),
            },
          ]
        : [],
    [acts, server, t],
  );
  const start = (empty: boolean) => (
    <ChannelStartLines
      topic={channel.topic}
      onInvite={
        userId && startInvites(server, empty)
          ? () => promptInvite({ userId, id: server.id, name: server.name })
          : undefined
      }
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
            value={
              // Only someone who left has it: not known yet.
              can(server, "moderate_members") && !partial ? setBanning : null
            }
          >
            <ModeratesHere.Provider value={can(server, "manage_messages")}>
              <ServerEmojiContext.Provider value={server.emoji}>
                <OpenProfile.Provider value={openProfile}>
                  <PanePersonPlace.Provider value={place}>
                    <CountsUnread.Provider value={post?.following ?? true}>
                      <FilesAbove.Provider value={post?.filesAbove ?? null}>
                        <MessagePane
                          key={chatId}
                          title={title}
                          notice={notice}
                          actions={actions}
                          channelId={chatId}
                          channelName={post?.title ?? channel.name}
                          mention={post ? "" : "#"}
                          about={
                            channel.topic && !post ? (
                              <ChannelTopicDetails topic={channel.topic} />
                            ) : null
                          }
                          path={conversationPath({
                            serverId: server.id,
                            channelId: chatId,
                          })}
                          voice={voice}
                          canSend={canSend}
                          canEdit={canWrite && !partial}
                          readOnlyNote={readOnlyNote}
                          preview={preview ? { writes } : undefined}
                          canReact={acts && can(server, "add_reactions")}
                          canSendFiles={acts && can(server, "send_files")}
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
                            name: channelTag(channel),
                            serverId: server.id,
                            ...(post && { forum: true }),
                          }}
                          menu={post ? undefined : menu}
                          start={start}
                          begin={post?.begin}
                          composer={post?.closed}
                          wideSearch={preview ? undefined : wideSearch}
                          footer={
                            <TypingBar
                              channelId={chatId}
                              members={server.members}
                            />
                          }
                          onDraftChange={typing.onChange}
                          onDraftStop={typing.stop}
                        />
                      </FilesAbove.Provider>
                    </CountsUnread.Provider>
                  </PanePersonPlace.Provider>
                </OpenProfile.Provider>
              </ServerEmojiContext.Provider>
            </ModeratesHere.Provider>
          </BanAuthor.Provider>
        </FlagsToModerators.Provider>
        <ChannelDialog
          server={server}
          // Saving keeps only the members it finds in the server.
          state={editing && !partial ? { mode: "edit", channel } : null}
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

/** Under the channel's name where it starts: its topic, and "Leute einladen"
 * (GEL-103) for who may. */
function ChannelStartLines({
  topic,
  onInvite,
}: {
  topic: string | null | undefined;
  onInvite: (() => void) | undefined;
}) {
  const t = useT(chat);
  return (
    <>
      {topic ? <TopicText topic={topic} /> : null}
      {onInvite ? (
        <div className="lr-history-start__actions">
          <Button size="sm" icon={<LinkIcon size={16} />} onClick={onInvite}>
            {t("start.invite")}
          </Button>
        </div>
      ) : null}
    </>
  );
}
