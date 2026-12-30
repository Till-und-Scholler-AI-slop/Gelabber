import { keepPreviousData, useQueries, useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";
import { useSession } from "../auth/session.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { AttachmentList } from "../components/Attachments.tsx";
import { Avatar } from "../components/Avatar.tsx";
import { BotLabel } from "../components/BotLabel.tsx";
import { placeholderColour } from "../components/imageBox.ts";
import {
  ArrowRightIcon,
  ChatIcon,
  CheckIcon,
  EyeIcon,
  FileIcon,
  HashIcon,
  SearchIcon,
  SpeakerIcon,
} from "../components/Icons.tsx";
import { InviteDialog } from "../components/InviteDialog.tsx";
import { MemberPanel, MemberPanelToggle } from "../components/MemberPanel.tsx";
import {
  mentionRenderer,
  messagePing,
} from "../components/mentionRenderer.tsx";
import { formatFull, formatWhen } from "../components/messageTime.ts";
import { isMac, keyNames } from "../components/shellShortcuts.ts";
import { showInbox } from "../components/inboxView.ts";
import { OpenViewer, type Viewed } from "../components/openViewer.ts";
import { Viewer } from "../components/Viewer.tsx";
import { useServerDialogs } from "../components/ServerMenu.tsx";
import { openSwitcher } from "../components/switcherOpen.ts";
import {
  useEmojiConversion,
  useWhenReady,
} from "../components/useEmojiConversion.ts";
import { Button } from "../components/ui/Button.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { FieldShell } from "../components/ui/FieldShell.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useOpenJoinRequests } from "../discover/queries.ts";
import { EventsSection } from "../events/EventsSection.tsx";
import { useMayPlanEvent } from "../events/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { voice as voiceTexts } from "../i18n/catalogs/voice.ts";
import { compareNames } from "../i18n/format.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { attachmentUrl, listMessages, thumbnailUrl } from "../messages/api.ts";
import { MessageContent } from "../messages/MessageContent.tsx";
import { plainText } from "../messages/markdown.ts";
import {
  mentionRoles,
  readableMentions,
  toWire,
  type LinkedChannel,
  type MentionMember,
  type MentionRole,
} from "../messages/mentions.ts";
import { JOIN_REQUESTS_FRAGMENT, messagePreview } from "../messages/notify.ts";
import { useKnownChannels } from "../servers/knownChannels.ts";
import { ReportNotices } from "../reports/ReportNotices.tsx";
import { requestMessageJump } from "../messages/messageJump.ts";
import { useSendMessage } from "../messages/queries.ts";
import { useMarkManyRead, useReadState } from "../messages/readState.ts";
import { formatSize } from "../messages/rules.ts";
import { ModeratesHere, useSpoilersShown } from "../messages/spoilers.ts";
import { plainLine } from "../messages/system.ts";
import type { Message } from "../messages/types.ts";
import { attachmentLabel } from "../messages/voiceMessage.ts";
import { stopVoicePlayback } from "../messages/voicePlayer.ts";
import { useBadges } from "../messages/useBadge.ts";
import {
  CALL_PEOPLE_SHOWN,
  callRooms,
  channelTag,
  chatHash,
  greetingKey,
  hasChat,
  isPicture,
  mentionsMe,
  missedCards,
  SHARED_ASKED,
  sharedShown,
  shownCount,
  tagsChannels,
  unreadTail,
  type CallRoom,
  type MissedCard,
} from "../servers/overview.ts";
import { contentNotice } from "../servers/contentWarning.ts";
import { can } from "../servers/permissions.ts";
import { peopleCount } from "../servers/roles.ts";
import { channelOrder } from "../servers/rows.ts";
import { listSharedFiles, type SharedFile } from "../servers/sharedFiles.ts";
import { RulesLink } from "../servers/Rules.tsx";
import { useActiveHold } from "../servers/timeout.ts";
import type { ServerDetail, ServerEmoji } from "../servers/types.ts";
import {
  ServerEmojiContext,
  useServerEmoji,
} from "../components/serverEmojiContext.ts";
import {
  EMPTY_LIVE,
  EMPTY_OCCUPANCY,
  useVoiceRoster,
} from "../voice/roster.ts";
import { canJoinVoice, joinCall } from "../voice/joinChannel.ts";
import { useVoice } from "../voice/session.ts";
import { useLivePreview } from "../voice/useLivePreview.ts";
import { useLiveWatchers } from "../voice/useLiveWatchers.ts";
import { currentCall, joinToWatch } from "../voice/watchLive.ts";
import { usePictureWakeLock } from "../voice/wakeLock.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import { useFirstSteps } from "../servers/firstSteps.ts";
import { FirstSteps } from "./FirstSteps.tsx";
import { Welcome } from "./Welcome.tsx";
import { WhiteboardLink } from "../whiteboard/WhiteboardLink.tsx";
import "./overview.css";
import { memberPicture } from "../people/displayName.ts";
import { holdsPosts } from "../servers/holdsPosts.ts";

/**
 * The server's front door (GEL-69, GEL-75): the sidebar has the channels,
 * the member list who is online, the call bar the call; here are the
 * account's handled reports (GEL-136), the server's welcome text (GEL-156) and rules,
 * who is in which call with the way in, the Lives, the planned events
 * (GEL-280), what was missed and what
 * was shared.
 */
export function CommunityOverview({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const missed = useMissed(server);
  useEffect(() => stopVoicePlayback, [server.id]);
  return (
    <ModeratesHere.Provider value={can(server, "manage_messages")}>
      <div className="community-overview-layout">
        <section
          className="community-overview"
          aria-label={t("overview.label")}
        >
          <div className="community-overview__bar">
            <ChatIcon size={18} />
            <span className="community-overview__title">
              {t("overview.label")}
            </span>
            <JumpField />
            <WhiteboardLink server={server} />
            <MemberPanelToggle />
          </div>
          <div className="community-overview__body">
            <div className="overview-main">
              <ReportNotices />
              <Greeting server={server} missed={missed} />
              <FirstSteps server={server} />
              <Calls server={server} />
              <Streams server={server} />
              {missed.cards.length > 0 ? (
                <ServerEmojiContext.Provider value={server.emoji}>
                  <Missed server={server} missed={missed} />
                </ServerEmojiContext.Provider>
              ) : null}
              <JoinRequestsLine server={server} />
              <EventsSection key={server.id} server={server} />
              <Welcome server={server} />
              <RulesLink server={server} />
              <WhiteboardLink
                server={server}
                className="overview-aside overview-whiteboard"
              />
            </div>
            <Shared server={server} shownMessages={missed.shownMessages} />
          </div>
        </section>
        <MemberPanel server={server} />
      </div>
    </ModeratesHere.Provider>
  );
}

/** "Springen zu …": the quick switcher, as Strg/⌘+K opens it. */
function JumpField() {
  const t = useT(shell);
  const mac = isMac();
  const { mod } = keyNames(mac);
  return (
    <button
      type="button"
      className="overview-jump"
      onClick={openSwitcher}
      aria-keyshortcuts={mac ? "Meta+K" : "Control+K"}
    >
      <SearchIcon size={15} />
      <span className="overview-jump__label">{t("switcher.open")}</span>
      <kbd>{mac ? `${mod}K` : `${mod}+K`}</kbd>
    </button>
  );
}

/** The greeting, and beside it the way to plan an event while none is. */
export function Greeting({
  server,
  missed,
}: {
  server: ServerDetail;
  missed: MissedState;
}) {
  const t = useT(servers);
  const name = useSession((s) => s.user?.name ?? "");
  // The hour as the page was drawn; a new visit greets anew.
  const [hour] = useState(() => new Date().getHours());
  const nothingNew =
    missed.loaded && missed.cards.length === 0 && !missed.forums;
  const { shown, hidden } = useFirstSteps(server);
  const plans = useMayPlanEvent(server);
  const { show, dialogs } = useServerDialogs(server);
  return (
    <div className="overview-hello">
      <div className="overview-hello__line">
        <h1 className="overview-greeting">{t(greetingKey(hour), { name })}</h1>
        {plans && !shown ? (
          <Button size="sm" variant="ghost" onClick={() => show("event")}>
            {t("events.create")}
          </Button>
        ) : null}
      </div>
      {nothingNew &&
      !shown &&
      !hidden &&
      peopleCount(server) === 1 &&
      can(server, "create_invites") ? (
        <Alone server={server} />
      ) : null}
      {dialogs}
    </div>
  );
}

/** Alone in the server: a hint and the way to invite someone, where the
 * first steps do not offer it. */
function Alone({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const [inviting, setInviting] = useState(false);
  return (
    <div className="overview-alone">
      <p>{t("overview.alone")}</p>
      <Button size="sm" onClick={() => setInviting(true)}>
        {t("overview.invite")}
      </Button>
      <InviteDialog
        server={server}
        open={inviting}
        onClose={() => setInviting(false)}
      />
    </div>
  );
}

/** Requests to join that wait for the viewer's answer, with the way to
 * their queue (GEL-146). */
export function JoinRequestsLine({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const open = useOpenJoinRequests(server);
  if (open === 0) return null;
  return (
    <p className="overview-requests">
      <span>{t("overview.joinRequestsWaiting", { count: open })}</span>
      <Link
        to="/s/$serverId/settings"
        params={{ serverId: server.id }}
        hash={JOIN_REQUESTS_FRAGMENT}
        className={buttonClass({ size: "sm", variant: "ghost" })}
      >
        {t("overview.joinRequestsOpen")}
      </Link>
    </p>
  );
}

// ---------------------------------------------------------------------------
// Im Anruf

/** How many empty voice channels the overview offers. */
const EMPTY_ROOMS_SHOWN = 3;

/** Who sits in which voice channel, one row each, with the way in. */
function Calls({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const heading = useId();
  const me = useUserId();
  const occupancy = useVoiceRoster(
    (s) => s.byServer[server.id] ?? EMPTY_OCCUPANCY,
  );
  const live = useVoiceRoster((s) => s.live[server.id] ?? EMPTY_LIVE);
  const call = useVoice(currentCall);
  const mine = call?.startsWith(`${server.id}/`)
    ? call.slice(server.id.length + 1)
    : null;
  const rooms = useMemo(() => {
    // My own seat counts at once, before the roster's echo is back.
    const seats =
      mine && me && occupancy[me]?.channelId !== mine
        ? { ...occupancy, [me]: { channelId: mine } }
        : occupancy;
    return callRooms(channelOrder(server), seats, live, mine);
  }, [server, occupancy, live, mine, me]);
  const { shown } = useFirstSteps(server);
  if (rooms.length === 0) return shown ? null : <EmptyRooms server={server} />;
  return (
    <section className="overview-calls" aria-labelledby={heading}>
      <h2 id={heading} className="overview-heading">
        {t("overview.calls")}
      </h2>
      <ul className="overview-calls__list">
        {rooms.map((room) => (
          <CallRow
            key={room.channel.id}
            server={server}
            room={room}
            elsewhere={call !== null && !room.mine}
          />
        ))}
      </ul>
    </section>
  );
}

/** Nobody is in a call: the first voice channels, each one press away. */
function EmptyRooms({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const navigate = useNavigate();
  const elsewhere = useVoice(currentCall) !== null;
  const rooms = channelOrder(server)
    .filter((channel) => channel.kind === "voice")
    .slice(0, EMPTY_ROOMS_SHOWN);
  if (rooms.length === 0 || !canJoinVoice(server)) return null;
  const join = (channelId: string, channelName: string) => {
    void navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: server.id, channelId },
    });
    joinCall({ serverId: server.id, channelId, channelName });
  };
  return (
    <ul
      className="overview-calls__list"
      aria-label={t("overview.voiceChannels")}
    >
      {rooms.map(({ id, name }, index) => (
        <li key={id} className="overview-call">
          <span className="overview-call__head">
            <SpeakerIcon size={16} className="overview-call__icon" />
            <span className="overview-call__name">{name}</span>
          </span>
          <span className="overview-call__actions">
            <Button
              size="sm"
              variant={index === 0 && !elsewhere ? "primary" : "secondary"}
              aria-label={t("overview.joinRoom", { room: name })}
              onClick={() => join(id, name)}
            >
              {t("overview.join")}
            </Button>
          </span>
        </li>
      ))}
    </ul>
  );
}

function CallRow({
  server,
  room,
  elsewhere,
}: {
  server: ServerDetail;
  room: CallRoom;
  /** The user is in another call: joining switches, as on the voice page. */
  elsewhere: boolean;
}) {
  const t = useT(servers);
  const tv = useT(voiceTexts);
  const navigate = useNavigate();
  const me = useUserId();
  const showPerson = useShownPerson();
  const members = new Map(server.members.map((m) => [m.user_id, m]));
  const people = room.people
    .map((id) => {
      const member = members.get(id);
      const account = member?.name ?? tv("people.member");
      return {
        id,
        name: showPerson({ id, name: account }).name,
        initials: account,
        avatar: member ? memberPicture(member) : null,
      };
    })
    .sort((a, b) => compareNames(a.name, b.name));
  const shown = people.slice(0, CALL_PEOPLE_SHOWN);
  const rest = people.length - shown.length;
  const channelId = room.channel.id;
  const open = () =>
    void navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: server.id, channelId },
    });
  // As "Beitreten" on the voice page: the page opens and the call starts.
  const join = () => {
    open();
    joinCall({
      serverId: server.id,
      channelId,
      channelName: room.channel.name,
    });
  };
  return (
    <li className="overview-call">
      <span className="overview-call__head">
        <SpeakerIcon size={16} className="overview-call__icon" />
        <span className="overview-call__name">{room.channel.name}</span>
        {room.live ? (
          <span className="overview-call__live">{t("overview.live")}</span>
        ) : null}
        <span className="overview-call__count">
          {t("overview.callPeople", { count: people.length })}
        </span>
      </span>
      <ul className="overview-call__people" aria-label={room.channel.name}>
        {shown.map((person) => (
          <li key={person.id} className="overview-call__person">
            <Avatar
              id={person.id}
              name={person.initials}
              url={person.avatar}
              decorative
            />
            <span>{person.id === me ? t("overview.you") : person.name}</span>
          </li>
        ))}
        {rest > 0 ? (
          <li className="overview-call__more">
            {t("overview.callMore", { count: rest })}
          </li>
        ) : null}
      </ul>
      <span className="overview-call__actions">
        {room.mine ? (
          <>
            <span className="overview-call__here">
              {t("overview.callHere")}
            </span>
            <Button size="sm" onClick={open}>
              {t("overview.open")}
            </Button>
          </>
        ) : canJoinVoice(server) ? (
          <Button
            size="sm"
            variant="primary"
            icon={<SpeakerIcon size={15} />}
            onClick={join}
          >
            {elsewhere ? tv("room.switchHere") : t("overview.join")}
          </Button>
        ) : (
          <Button size="sm" onClick={open}>
            {t("overview.open")}
          </Button>
        )}
      </span>
    </li>
  );
}

// ---------------------------------------------------------------------------
// Lives

type Live = { channelId: string; userId: string };

/** Everyone in the server live with a screen, in the order they went live. */
export function Streams({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const lives = useVoiceRoster((s) => s.live[server.id] ?? EMPTY_LIVE);
  const known = new Set(server.channels.map((c) => c.id));
  const entries: Live[] = Object.entries(lives).flatMap(
    ([channelId, people]) =>
      known.has(channelId)
        ? Object.entries(people)
            .filter(([, kinds]) => kinds.s === true)
            .map(([userId]) => ({ channelId, userId }))
        : [],
  );
  if (entries.length === 0) return null;
  return (
    <section className="overview-streams" aria-label={t("overview.streams")}>
      {entries.map((live) => (
        <StreamCard
          key={`${live.channelId}/${live.userId}`}
          server={server}
          live={live}
        />
      ))}
    </section>
  );
}

function StreamCard({ server, live }: { server: ServerDetail; live: Live }) {
  const t = useT(servers);
  const navigate = useNavigate();
  const me = useUserId();
  const own = live.userId === me;
  const member = server.members.find((m) => m.user_id === live.userId);
  const name = useShownPerson()({
    id: live.userId,
    name: member?.name ?? "",
  }).name;
  const channel = server.channels.find((c) => c.id === live.channelId);
  // The picture only where the call already has it: my own screen, or a
  // Live I watch in the call I am in. Outside, its preview image or the
  // avatar stands in.
  const stream = useVoice((s) =>
    s.status === "joined" &&
    s.serverId === server.id &&
    s.channelId === live.channelId
      ? own
        ? s.localScreen
        : (s.remote[live.userId]?.s ?? null)
      : null,
  );
  const preview = useLivePreview(server, stream ? null : live);
  const here = useVoice(
    (s) =>
      s.status === "joined" &&
      s.serverId === server.id &&
      s.channelId === live.channelId,
  );
  const watchers = useLiveWatchers({
    serverId: server.id,
    channelId: live.channelId,
    owner: live.userId,
    members: server.members,
  }).watching.length;
  const open = () => {
    void navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: server.id, channelId: live.channelId },
    });
    // Outside a call this joins it with the Live watched from the start;
    // in this call it watches; in another one only the page opens.
    if (!own && !here && can(server, "join_voice"))
      joinToWatch({
        serverId: server.id,
        channelId: live.channelId,
        channelName: channel?.name ?? null,
        people: [live.userId],
      });
  };
  const label = own ? t("overview.ownScreen") : t("overview.watch", { name });
  return (
    <button
      type="button"
      className="overview-stream"
      onClick={open}
      aria-label={label}
    >
      <span className="overview-stream__picture">
        {stream ? (
          <StreamVideo stream={stream} own={own} />
        ) : preview ? (
          <img src={preview} alt="" />
        ) : (
          <span className="overview-stream__stand-in">
            <Avatar
              id={live.userId}
              name={member?.name ?? ""}
              url={member ? memberPicture(member) : null}
              size="lg"
              decorative
            />
          </span>
        )}
        <span className="overview-stream__live" aria-hidden="true">
          {t("overview.live")}
        </span>
        <span
          className="overview-stream__viewers"
          title={t("overview.viewers", { count: watchers })}
        >
          <EyeIcon size={14} />
          <span aria-hidden="true">{watchers}</span>
          <span className="sr-only">
            {t("overview.viewers", { count: watchers })}
          </span>
        </span>
      </span>
      {/* Flat (GEL-75): the picture small on the left, who and where
          beside it. The whole card stays one button. */}
      <span className="overview-stream__info">
        <span className="overview-stream__by">
          <Avatar
            id={live.userId}
            name={member?.name ?? ""}
            url={member ? memberPicture(member) : null}
            decorative
          />
          <span className="overview-stream__name">
            {own ? t("overview.you") : name}
          </span>
        </span>
        {channel ? (
          <span className="overview-stream__channel">
            <SpeakerIcon size={13} />
            <span>{channel.name}</span>
          </span>
        ) : null}
        <span
          className="overview-stream__go"
          data-own={own ? "" : undefined}
          aria-hidden="true"
        >
          {own ? null : <EyeIcon size={14} />}
          {own ? t("overview.open") : t("overview.watchShort")}
        </span>
      </span>
    </button>
  );
}

/** A Live's picture, muted: its sound belongs to the call. Someone else's
 * keeps the screen on while it plays, as on the stage (GEL-152): from its
 * first frame, not while the card still waits for one. */
export function StreamVideo({
  stream,
  own,
}: {
  stream: MediaStream;
  own: boolean;
}) {
  const ref = useRef<HTMLVideoElement>(null);
  const playing = usePictureWakeLock(stream, !own);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.srcObject = stream;
    void el.play().catch(() => {});
    return () => {
      el.srcObject = null;
    };
  }, [stream]);
  return (
    <video
      ref={ref}
      muted
      autoPlay
      playsInline
      aria-hidden="true"
      {...playing}
    />
  );
}

// ---------------------------------------------------------------------------
// Verpasst

type MissedState = {
  cards: MissedCard[];
  hidden: number;
  alone: boolean;
  messages: ReadonlyMap<string, Message[] | undefined>;
  /** Messages the cards show: "Geteilt" leaves their files out. */
  shownMessages: ReadonlySet<string>;
  loaded: boolean;
  /** Forums with unread replies: the sidebar counts them, no card does. */
  forums: boolean;
};

/** The unread channels and their newest unread messages. A new message
 * changes the channel's newest order, and its card asks again. */
function useMissed(server: ServerDetail): MissedState {
  const userId = useUserId();
  const generation = scopeGeneration();
  const badges = useBadges();
  const { data } = useReadState();
  const rows = useMemo(
    () => new Map((data ?? []).map((row) => [row.channel_id, row])),
    [data],
  );
  const { cards, hidden } = missedCards(server.channels, rows, badges);
  const alone = cards.length === 1;
  const results = useQueries({
    queries: cards.map((card) => {
      const count = shownCount(card, alone);
      return {
        queryKey: [
          "user",
          userId,
          generation,
          "overview-missed",
          card.channel.id,
          card.latest,
          card.readOrder,
          count,
        ],
        queryFn: async ({ signal }: { signal: AbortSignal }) =>
          unreadTail(
            (await listMessages(card.channel.id, { limit: count }, signal))
              .messages,
            card.readOrder,
            count,
          ),
        enabled:
          Boolean(userId) && contentNotice(server, card.channel.id) === null,
        staleTime: 30_000,
        retry: false,
        // The old messages stay until the new ones are there.
        placeholderData: keepPreviousData,
      };
    }),
  });
  const messages = new Map(
    cards.map((card, n) => [
      card.channel.id,
      // Marked since they came: they go (GEL-264).
      contentNotice(server, card.channel.id) ? undefined : results[n]?.data,
    ]),
  );
  const shownMessages = new Set(
    [...messages.values()].flatMap((list) => (list ?? []).map((m) => m.id)),
  );
  return {
    cards,
    hidden,
    alone,
    messages,
    shownMessages,
    loaded: data !== undefined,
    forums: server.channels.some(
      (channel) =>
        holdsPosts(channel.kind) && (badges.get(channel.id)?.count ?? 0) > 0,
    ),
  };
}

function Missed({
  server,
  missed,
}: {
  server: ServerDetail;
  missed: MissedState;
}) {
  const t = useT(servers);
  const heading = useId();
  const blocked = useBlockedIds();
  // Kept by channel: a card that moves down keeps what was typed in it.
  const [drafts, setDrafts] = useState<ReadonlyMap<string, string>>(
    () => new Map(),
  );
  const members: MentionMember[] = server.members.map((member) => ({
    id: member.user_id,
    name: member.name,
  }));
  const roles = mentionRoles(server);
  return (
    <section className="overview-missed" aria-labelledby={heading}>
      <h2 id={heading} className="overview-heading">
        {t("overview.missed")}
      </h2>
      <div className="overview-cards">
        {missed.cards.map((card, n) => (
          <MissedChannel
            key={card.channel.id}
            server={server}
            card={card}
            messages={missed.messages
              .get(card.channel.id)
              // As the chat folds them: whoever the user blocks is left
              // out here, and counted in "x weitere".
              ?.filter((message) => !blocked.has(message.author.id))}
            alone={missed.alone}
            reply={
              n === 0
                ? {
                    text: drafts.get(card.channel.id) ?? "",
                    setText: (text) =>
                      setDrafts((old) =>
                        new Map(old).set(card.channel.id, text),
                      ),
                  }
                : null
            }
            members={members}
            roles={roles}
          />
        ))}
        {missed.hidden > 0 ? (
          <MoreChannels serverId={server.id} count={missed.hidden} />
        ) : null}
      </div>
    </section>
  );
}

/** The unread channels past the cards: the inbox's unread tab shows them,
 * kept to this server (GEL-221). */
export function MoreChannels({
  serverId,
  count,
}: {
  serverId: string;
  count: number;
}) {
  const t = useT(servers);
  return (
    <button
      type="button"
      className="overview-cards__hidden"
      onClick={() => showInbox({ tab: "unread", serverId })}
    >
      {t("overview.moreChannels", { count })}
      <ArrowRightIcon size={14} />
    </button>
  );
}

export function MissedChannel({
  server,
  card,
  messages,
  alone,
  reply,
  members,
  roles,
}: {
  server: ServerDetail;
  card: MissedCard;
  messages: Message[] | undefined;
  alone: boolean;
  /** Only the first card has a reply field: its text, kept by channel. */
  reply: { text: string; setText: (text: string) => void } | null;
  members: readonly MentionMember[];
  roles: readonly MentionRole[];
}) {
  const t = useT(servers);
  const knownChannels = useKnownChannels();
  const markRead = useMarkManyRead();
  const shown = useShownPerson();
  const heading = useId();
  // No reply field during a timeout (GEL-113) or a waiting period
  // (GEL-157), or before the rules (GEL-160) are accepted; the chat says
  // which.
  const hold = useActiveHold(server);
  const { channel } = card;
  const hidden = contentNotice(server, channel.id) !== null;
  const voice = channel.kind === "voice";
  // A voice channel's card leads to its chat, beside the stage (GEL-512).
  const to = {
    to: "/s/$serverId/c/$channelId",
    params: { serverId: server.id, channelId: channel.id },
    hash: chatHash(channel),
  } as const;
  // Until the messages are there, how many more is not known yet.
  const more = messages ? Math.max(0, card.unread - messages.length) : 0;
  const name = (
    <Link {...to} id={heading} className="overview-card__name">
      {voice ? <SpeakerIcon size={16} /> : <HashIcon size={16} />}
      <span>{channel.name}</span>
    </Link>
  );
  const count = (
    <span className="overview-card__new">
      {t("overview.new", { count: card.unread })}
    </span>
  );
  const actions = (
    <span className="overview-card__actions">
      {/* A narrow card shows the check alone (GEL-250); name and tooltip
          keep the words. */}
      <button
        type="button"
        className="overview-card__action"
        aria-label={t("overview.markRead")}
        title={t("overview.markRead")}
        onClick={() =>
          // Failed, the card stays: the chat's "Als gelesen markieren" does the same.
          void markRead({ channel: channel.id }).catch(() => {})
        }
      >
        <CheckIcon size={15} />
        <span className="overview-card__action-text">
          {t("overview.markRead")}
        </span>
      </button>
      <Link {...to} className="overview-card__action">
        {t("overview.open")}
        <ArrowRightIcon size={15} />
      </Link>
    </span>
  );
  // A busy channel without a mention is one line (GEL-75): its name, the
  // count, the newest message and the two actions.
  if (card.busy && !alone) {
    const last = messages?.at(-1);
    return (
      <section
        className="overview-card overview-card--line"
        data-busy=""
        aria-labelledby={heading}
      >
        <div className="overview-card__head">
          {name}
          {count}
          <span className="overview-card__preview">
            {hidden ? (
              t("contentNotice.hidden")
            ) : last ? (
              <>
                <span className="overview-card__preview-author">
                  {shown(last.author).name}
                  <BotLabel of={last.author} />:
                </span>{" "}
                {linePreview(last, members, roles, knownChannels, server.emoji)}
              </>
            ) : null}
          </span>
          {actions}
        </div>
      </section>
    );
  }
  return (
    <section className="overview-card" aria-labelledby={heading}>
      <div className="overview-card__head">
        {name}
        {card.mentioned ? (
          <span
            className="overview-card__at"
            role="img"
            aria-label={t("overview.mentioned")}
          >
            @
          </span>
        ) : null}
        {count}
        {actions}
      </div>
      {hidden ? (
        <p className="overview-card__hidden">{t("contentNotice.hidden")}</p>
      ) : null}
      {messages?.map((message) => (
        <OverviewMessage
          key={message.id}
          message={message}
          members={members}
          roles={roles}
        />
      ))}
      {more > 0 ? (
        <Link {...to} className="overview-card__more">
          {alone
            ? t("overview.older", { count: more })
            : t("overview.more", { count: more })}
          <ArrowRightIcon size={14} />
        </Link>
      ) : null}
      {reply && !hidden && !hold && can(server, "send_messages") ? (
        <ReplyField
          channelId={channel.id}
          channelName={channelTag(channel)}
          members={members}
          roles={roles}
          channels={server.channels}
          text={reply.text}
          setText={reply.setText}
        />
      ) : null}
    </section>
  );
}

/** A message as one line of plain text, as a notification shows it. */
function linePreview(
  message: Message,
  members: readonly MentionMember[],
  roles: readonly MentionRole[],
  channels: readonly LinkedChannel[],
  emoji: readonly ServerEmoji[],
): string {
  return messagePreview(
    message,
    plainLine(message) ??
      readableMentions(
        plainText(message.content),
        members,
        roles,
        channels,
        emoji,
      ),
  );
}

/** A message as the chat shows it: avatar, name, time, text, files. */
function OverviewMessage({
  message,
  members,
  roles,
}: {
  message: Message;
  members: readonly MentionMember[];
  roles: readonly MentionRole[];
}) {
  const me = useUserId();
  const locale = useCurrentLocale();
  const [viewed, setViewed] = useState<Viewed | null>(null);
  // As the viewer sees them in the server (GEL-91).
  const shown = useShownPerson();
  const renderMention = useMemo(
    () =>
      mentionRenderer(
        members,
        roles,
        me,
        message.content,
        messagePing(message),
        (member) => shown(member).name,
      ),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `locale` remakes it
    [members, roles, me, message, locale, shown],
  );
  const line = plainLine(message);
  return (
    <article
      className="overview-message"
      data-mentioned={mentionsMe(message, me) ? "" : undefined}
    >
      <Avatar
        id={message.author.id}
        name={message.author.name}
        url={shown(message.author).avatarUrl}
      />
      <div className="overview-message__body">
        <div className="overview-message__top">
          <span className="overview-message__author">
            {shown(message.author).name}
          </span>
          <BotLabel of={message.author} />
          <time
            dateTime={message.created_at}
            title={formatFull(message.created_at)}
          >
            {formatWhen(message.created_at)}
          </time>
        </div>
        {line ? (
          <div className="overview-message__text">{line}</div>
        ) : message.content ? (
          <div className="overview-message__text">
            <MessageContent
              content={message.content}
              renderMention={renderMention}
            />
          </div>
        ) : null}
        <OpenViewer.Provider value={setViewed}>
          <AttachmentList attachments={message.attachments ?? []} />
        </OpenViewer.Provider>
        <Viewer viewed={viewed} onClose={() => setViewed(null)} />
      </div>
    </article>
  );
}

/** "Antworten in #kanal" (or a voice channel's name): Enter sends, as in the chat. */
function ReplyField({
  channelId,
  channelName,
  members,
  roles,
  channels,
  text,
  setText,
}: {
  channelId: string;
  /** `channelTag`: "#allgemein", or a voice channel's name. */
  channelName: string;
  members: readonly MentionMember[];
  roles: readonly MentionRole[];
  channels: readonly LinkedChannel[];
  text: string;
  setText: (text: string) => void;
}) {
  const t = useT(servers);
  const user = useSession((s) => s.user);
  const send = useSendMessage(channelId, {
    id: user?.id ?? "",
    name: user?.name ?? "",
    avatar_url: user?.avatar_url ?? null,
  });
  const label = t("overview.reply", { channel: channelName });
  const emojiCodes = useEmojiConversion(text, useServerEmoji());
  const sendReady = useWhenReady(
    emojiCodes.ready,
    `${channelId} ${text}`,
    () => {
      const content = text.trim();
      if (!content || !user) return;
      // A typed `@Name` of a member or role is sent as its mention, a
      // `#name` of a channel as its link and a `:name:` as its emoji, as the composer sends them.
      send.mutate({
        content: emojiCodes.convert(
          toWire(content, members, roles, undefined, channels),
        ),
      });
      setText("");
    },
  );
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (
      event.key !== "Enter" ||
      event.shiftKey ||
      event.nativeEvent.isComposing
    )
      return;
    event.preventDefault();
    sendReady();
  };
  return (
    <FieldShell as="label" className="overview-reply">
      <span className="sr-only">{label}</span>
      <Input
        bare
        value={text}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={onKeyDown}
        placeholder={label}
        maxLength={4000}
      />
      <kbd aria-hidden="true">Enter{/* i18n-ok */}</kbd>
    </FieldShell>
  );
}

// ---------------------------------------------------------------------------
// Geteilt

/** Files sent in the server's text channels and voice channel chats,
 * newest first, leaving out what "Verpasst" already shows. */
function Shared({
  server,
  shownMessages,
}: {
  server: ServerDetail;
  shownMessages: ReadonlySet<string>;
}) {
  const t = useT(servers);
  const heading = useId();
  const userId = useUserId();
  const generation = scopeGeneration();
  const { data: readState } = useReadState();
  // A new message anywhere in the server may carry a file.
  const newest = (readState ?? [])
    .filter((row) => row.server_id === server.id)
    .reduce((max, row) => Math.max(max, row.latest_order ?? 0), 0);
  const { data } = useQuery({
    queryKey: ["user", userId, generation, "shared-files", server.id, newest],
    queryFn: ({ signal }) => listSharedFiles(server.id, SHARED_ASKED, signal),
    enabled: Boolean(userId),
    staleTime: 30_000,
    retry: false,
    placeholderData: keepPreviousData,
  });
  const blocked = useBlockedIds();
  const files = sharedShown(
    (data ?? []).filter(
      (file) =>
        !blocked.has(file.author.id) &&
        contentNotice(server, file.channel_id) === null,
    ),
    shownMessages,
  );
  if (files.length === 0) return null;
  const tags = new Map(
    server.channels.filter(hasChat).map((c) => [c.id, channelTag(c)]),
  );
  const several = tagsChannels(files);
  return (
    <aside className="overview-shared" aria-labelledby={heading}>
      <h2 id={heading} className="overview-heading">
        {t("overview.shared")}
      </h2>
      <ul className="overview-shared__list">
        {files.map((file) => (
          <li key={file.id}>
            <SharedItem
              server={server}
              file={file}
              channel={several ? (tags.get(file.channel_id) ?? null) : null}
            />
          </li>
        ))}
      </ul>
    </aside>
  );
}

export function SharedItem({
  server,
  file,
  channel,
}: {
  server: ServerDetail;
  file: SharedFile;
  /** The channel's `channelTag`, where the files come from more than one. */
  channel: string | null;
}) {
  const t = useT(servers);
  const tc = useT(chat);
  const author = useShownPerson()(file.author);
  const navigate = useNavigate();
  const covered = !useSpoilersShown() && Boolean(file.spoiler);
  const open = () => {
    requestMessageJump({
      channelId: file.channel_id,
      messageId: file.message_id,
    });
    // A voice channel's file opens in its chat (GEL-512).
    void navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: server.id, channelId: file.channel_id },
      hash: chatHash(server.channels.find((c) => c.id === file.channel_id)),
    });
  };
  // One size for pictures and files (GEL-75): 160 × 100, never stretched,
  // who sent it and when below.
  return (
    <button type="button" className="overview-shared__tile" onClick={open}>
      {isPicture(file.content_type) ? (
        <span
          className={`overview-shared__picture${covered ? " is-covered" : ""}`}
          style={{ backgroundColor: placeholderColour(file) }}
        >
          <img
            src={
              file.thumbnail
                ? thumbnailUrl(file.id, 400)
                : attachmentUrl(file.id)
            }
            alt={
              (covered ? undefined : file.description) ??
              t("overview.pictureBy", { name: author.name })
            }
            loading="lazy"
          />
          {covered ? (
            <span className="lr-spoiler-label">{tc("attachment.spoiler")}</span>
          ) : null}
          {channel ? (
            <span className="overview-shared__tag">{channel}</span>
          ) : null}
        </span>
      ) : (
        <span className="overview-shared__file">
          <FileIcon size={22} />
          <span className="overview-shared__text">
            <span className="overview-shared__filename">
              {covered ? tc("attachment.spoiler") : attachmentLabel(file)}
            </span>
            <span className="overview-shared__meta">
              {channel
                ? t("overview.fileMeta", {
                    name: channel,
                    detail: formatSize(file.size),
                  })
                : formatSize(file.size)}
            </span>
          </span>
        </span>
      )}
      <span className="overview-shared__by">
        <Avatar
          id={file.author.id}
          name={file.author.name}
          url={author.avatarUrl}
          decorative
        />
        <span className="overview-shared__name">{author.name}</span>
        <BotLabel of={file.author} />
        <time dateTime={file.created_at} title={formatFull(file.created_at)}>
          {formatWhen(file.created_at)}
        </time>
      </span>
    </button>
  );
}
