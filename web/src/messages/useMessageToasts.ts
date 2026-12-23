import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "@tanstack/react-router";
import { useEffect, useLayoutEffect, useRef } from "react";

import { serverNow } from "../api/client.ts";
import { blocksAuthor, useBlocks } from "../blocks/queries.ts";
import { scopeGeneration, stampHolds, type ScopeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { notifiedName } from "../components/personName.ts";
import { conversationName } from "../dms/group.ts";
import { dmKeys } from "../dms/queries.ts";
import type { Conversation } from "../dms/types.ts";
import { contentNotice } from "../servers/contentWarning.ts";
import { knownChannels } from "../servers/knownChannels.ts";
import { readPlace, serverKeys } from "../servers/queries.ts";
import type { Channel, ServerDetail, ServerEmoji } from "../servers/types.ts";
import { playMessageSound } from "../voice/callSounds.ts";
import { isDoNotDisturb } from "../presence/mode.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { useVoice } from "../voice/session.ts";
import { useInstallation } from "../pwa/install.ts";
import { getGateway } from "../ws/client.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import type { ChatEvent } from "../ws/protocol.ts";
import { offerNotifications } from "../pwa/notificationOffer.ts";
import {
  closeMessageNotifications,
  oneCue,
  showMessageNotification,
  silenceWhileViewing,
  type MessageNotification,
} from "../pwa/notifications.ts";
import {
  LIVE_MESSAGE_MS,
  conversationPath,
  createNotificationDedupe,
  createNotificationPacing,
  isDmTopic,
  messageNotificationDecision,
  messagePreview,
  messageSoundInFront,
} from "./notify.ts";
import {
  countsAsMention,
  readableMentions,
  type MentionMember,
} from "./mentions.ts";
import { plainText } from "./markdown.ts";
import { plainLine } from "./system.ts";
import { wantsNotification } from "./notifyLevel.ts";
import {
  messageNotificationText,
  titlePart,
  useNotificationPrivacy,
} from "./notificationPrivacy.ts";
import {
  conversationSetting,
  settingsKey,
  useNotificationSettings,
  type NotificationSetting,
} from "./notificationSettings.ts";
import { readKey, type ReadState } from "./readState.ts";
import { useMessageToasts, type MessageToast } from "./toasts.ts";
import {
  askForVoiceChat,
  messagePopup,
  useViewedConversation,
  useVoiceChatState,
} from "../components/voiceChatState.ts";
import type { Message } from "./types.ts";
import { isMessage } from "../api/wire.ts";
import {
  displayName,
  serverLooks,
  shownPerson,
  type ServerLooks,
} from "../people/displayName.ts";
import { nicknamesOf } from "../people/nicknames.ts";
import { asGif } from "./types.ts";
import { announcedElsewhere } from "../pwa/notifiers.ts";
import { cachedPost } from "../forums/queries.ts";
import { postName } from "../forums/postName.ts";

/** The new message of a create event; the message cache reports a malformed
 *  one, and no toast shows for it. */
function asCreated(delta: unknown): Message | null {
  if (!isMessage(delta)) return null;
  return { ...delta, gif: asGif(delta.gif) };
}

/** What an event announces to `userId`: a new message, or one an edit
 * mentions them in for the first time (GEL-217), which is announced as a
 * new mention would be, as of the edit. */
function announcedMessage(
  event: ChatEvent,
  userId: string,
): { message: Message; at: string; key: string } | null {
  if (!event.c || (event.t !== "c" && event.t !== "e")) return null;
  const message = asCreated(event.d);
  // A line the server wrote only counts as unread (GEL-90).
  if (!message || message.system) return null;
  if (event.t === "c")
    return { message, at: message.created_at, key: message.id };
  if (!message.mentioned_now?.includes(userId)) return null;
  return {
    message,
    at: message.edited_at ?? message.created_at,
    key: `${message.id}:mentioned`,
  };
}

/** The message of an `mp` frame as the event of its post's topic, which this
 * account does not have: written, or edited to name it. */
export function mentionEvent(
  serverId: string,
  message: { channel_id: string; mentioned_now?: string[] },
  userId: string,
): ChatEvent {
  return {
    op: "e",
    t: message.mentioned_now?.includes(userId) ? "e" : "c",
    s: serverId,
    c: message.channel_id,
    n: 0,
    d: message,
  };
}

/** Where an event or a notice happened: server `s`, channel `c`. */
type Place = Pick<ChatEvent, "s" | "c">;

/** The server channel of an event, from what is cached. */
export function channelOf(
  client: ReturnType<typeof useQueryClient>,
  userId: string,
  generation: number,
  event: Place,
): Channel | undefined {
  return client
    .getQueryData<ServerDetail>(serverKeys.detail(userId, generation, event.s))
    ?.channels.find((row) => row.id === event.c);
}

/** My roles in a server, from its cached detail; undefined while that is
 * not cached. */
function myRoles(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
): string[] | undefined {
  return client
    .getQueryData<ServerDetail>(serverKeys.detail(userId, generation, serverId))
    ?.members.find((member) => member.user_id === userId)?.role_ids;
}

/** Where a toast says the message landed. */
export function channelLabel(
  client: ReturnType<typeof useQueryClient>,
  userId: string,
  generation: number,
  event: Place,
  dm: boolean,
): string {
  // A DM's author already names the conversation: the place says what it
  // is. A group says its name (GEL-311).
  if (dm) {
    const group = listedConversation(client, userId, generation, event.c);
    return group?.kind === "group"
      ? conversationName(group, userId)
      : translate(chat, "toast.directMessage");
  }
  if (!event.c) return translate(chat, "toast.channel");
  const channel = channelOf(client, userId, generation, event);
  if (!channel) return translate(chat, "toast.channel");
  return channel.kind === "voice"
    ? translate(chat, "toast.voiceChat", { voice: channel.name })
    : `#${channel.name}`;
}

/** The post an event happened in, as far as it is known here: one the account
 * follows has an unread row, an open one its card. */
type PostOf = { forumId: string; title: string; following: boolean };

function postOf(
  client: QueryClient,
  stamp: ScopeStamp,
  { c }: Place,
): PostOf | undefined {
  if (!c) return undefined;
  const row = client
    .getQueryData<ReadState[]>(readKey(stamp))
    ?.find((current) => current.channel_id === c);
  if (row?.forum_id)
    return {
      forumId: row.forum_id,
      title: row.title ?? "",
      following: row.following ?? true,
    };
  const post = cachedPost(client, stamp, c);
  return (
    post && {
      forumId: post.forum_id,
      title: post.title,
      following: post.following,
    }
  );
}

/** Where a message landed, with its server: "#allgemein · Runde", "hilfe › Wie
 * richte ich… · Runde". Each part is cut on its own, so a long channel name
 * leaves the server in a notification's title. Someone wrote a post's title,
 * so an unconfirmed content warning of its forum leaves it out (GEL-264). */
export function placeLabel(
  client: QueryClient,
  stamp: ScopeStamp,
  place: Place,
  dm: boolean,
  post: Pick<PostOf, "forumId" | "title"> | undefined = dm
    ? undefined
    : postOf(client, stamp, place),
): string {
  const { userId, generation } = stamp;
  const forum =
    post &&
    channelOf(client, userId, generation, { s: place.s, c: post.forumId });
  const title =
    post && !contentHidden(client, stamp, place, post.forumId)
      ? post.title
      : "";
  const where = forum
    ? postName(titlePart(forum.name), titlePart(title))
    : titlePart(title || channelLabel(client, userId, generation, place, dm));
  const server = dm ? undefined : serverName(client, userId, generation, place);
  return server ? `${where} · ${titlePart(server)}` : where;
}

/** The conversation of the DM list with id `channelId`, if cached. */
function listedConversation(
  client: ReturnType<typeof useQueryClient>,
  userId: string,
  generation: number,
  channelId: string | undefined,
): Conversation | undefined {
  return client
    .getQueryData<Conversation[]>(dmKeys.list(userId, generation))
    ?.find((row) => row.id === channelId);
}

/** Names for the mention tokens of a preview, from what is cached: the
 * members, and a server's roles. */
function conversationNames(
  client: ReturnType<typeof useQueryClient>,
  userId: string,
  generation: number,
  event: ChatEvent,
  dm: boolean,
): {
  members: MentionMember[];
  roles: MentionMember[];
  emoji?: ServerEmoji[];
} {
  const me = useSession.getState().user;
  const own = me ? [{ id: me.id, name: me.name }] : [];
  if (dm) {
    const listed = listedConversation(client, userId, generation, event.c);
    const others =
      listed === undefined
        ? []
        : listed.kind === "dm"
          ? [listed.peer]
          : listed.members.filter((member) => member.id !== me?.id);
    return {
      members: [
        ...own,
        ...others.map((person) => ({ id: person.id, name: person.name })),
      ],
      roles: [],
    };
  }
  const server = client.getQueryData<ServerDetail>(
    serverKeys.detail(userId, generation, event.s),
  );
  return {
    members: (server?.members ?? []).map((m) => ({
      id: m.user_id,
      name: m.name,
    })),
    roles: (server?.roles ?? []).map((r) => ({ id: r.id, name: r.name })),
    emoji: server?.emoji,
  };
}

/** What members show in the event's server (GEL-91, GEL-94), as cached;
 * none in a DM. */
export function eventLooks(
  client: ReturnType<typeof useQueryClient>,
  userId: string,
  generation: number,
  event: Place,
  dm: boolean,
): ServerLooks {
  if (dm) return null;
  const members = client.getQueryData<ServerDetail>(
    serverKeys.detail(userId, generation, event.s),
  )?.members;
  return members ? serverLooks(members) : null;
}

/** Whether the user still has to confirm the content warning of the place's
 * `listed` channel, a post's forum, or of its server (GEL-264), as cached. A
 * channel that is not known here counts as hidden, unless nothing in its
 * server is. */
function contentHidden(
  client: QueryClient,
  stamp: ScopeStamp,
  place: Place,
  listed: string,
): boolean {
  const detail = client.getQueryData<ServerDetail>(
    serverKeys.detail(stamp.userId, stamp.generation, place.s),
  );
  if (detail && contentNotice(detail, listed)) return true;
  const rows = client.getQueryData<ReadState[]>(readKey(stamp));
  const row = rows?.find((current) => current.channel_id === listed);
  if (row) return row.content_hidden === true;
  // What this device kept of the server may be from before the warning.
  if (detail && !detail.saved)
    return (
      !detail.channels.some((channel) => channel.id === listed) &&
      (detail.channel_notices ?? []).length > 0
    );
  return (
    rows?.some(
      (current) => current.server_id === place.s && current.content_hidden,
    ) ?? true
  );
}

/** The server's name, for a notification's title; none while its detail is
 * not cached. */
export function serverName(
  client: ReturnType<typeof useQueryClient>,
  userId: string,
  generation: number,
  event: Place,
): string | undefined {
  return client.getQueryData<ServerDetail>(
    serverKeys.detail(userId, generation, event.s),
  )?.name;
}

/** What the window and the switches say when a message arrives. */
export type MessageDevice = {
  /** The `messageToasts` switch. */
  toasts: boolean;
  /** The `voiceChatPreview` switch: the popup over a voice channel's stage
   * (GEL-211). */
  voiceChatPreview: boolean;
  /** The voice channel page that is open, and whether its chat shows. */
  voiceChatPage: Parameters<typeof messagePopup>[0];
  /** The `desktopNotify` switch. */
  desktop: boolean;
  /** The `openConversationSound` switch. */
  openConversationSound: boolean;
  hidden: boolean;
  focused: boolean;
  viewingChannelId: string | undefined;
  doNotDisturb: boolean;
  mobile: boolean;
  deafened: boolean;
};

export type MessageNoticeDeps = {
  client: QueryClient;
  userId: string;
  generation: number;
  /** Still the account and session the listener started for. */
  holds: () => boolean;
  /** Local clock, for pacing. */
  now: () => number;
  serverNow: () => number;
  device: () => MessageDevice;
  /** pwa/notifiers.ts `announcedElsewhere`. */
  elsewhere: (channelId: string) => "viewed" | "native" | null;
  toast: (toast: Omit<MessageToast, "id" | "count" | "at">) => void;
  notify: (
    notification: MessageNotification,
    onClick: () => void,
  ) => Promise<"worker" | "page" | "viewed" | "none">;
  /** callSounds.ts `playMessageSound`; `messageSound` is its switch. */
  sound: () => void;
  /** Plays the cue unless another window of the account just did
   * (pwa/notifications.ts `oneCue`). */
  turn: (play: () => void) => void;
  /** `voiceChat`: a voice channel's chat, opened on its page (GEL-211). */
  open: (
    dm: boolean,
    serverId: string,
    channelId: string,
    voiceChat: boolean,
  ) => void;
  /** A direct message or a mention that is wanted arrived: the moment to
   * offer notifications (pwa/notificationOffer.ts). */
  addressed: () => void;
};

export type MessageNoticeMemory = {
  first: ReturnType<typeof createNotificationDedupe>;
  pacing: ReturnType<typeof createNotificationPacing>;
  /** One sound for a burst across conversations. */
  sound: ReturnType<typeof createNotificationPacing>;
  /** Per conversation, the messages `pacing` kept from being shown since
   * the last notification: the next one counts them. */
  missed: Map<string, number>;
};

export function createMessageNoticeMemory(): MessageNoticeMemory {
  return {
    first: createNotificationDedupe(),
    pacing: createNotificationPacing(),
    sound: createNotificationPacing(),
    missed: new Map(),
  };
}

/** One gateway chat event in; a popup, a system notification and the cue
 * out, as the conversation's level and this device's switches want them.
 * `named` is the post of a message that names the account in one it does not
 * follow, or that is new in one it follows after a quiet time (`mp`,
 * GEL-272). */
export function createMessageNotices(
  deps: MessageNoticeDeps,
  memory: MessageNoticeMemory = createMessageNoticeMemory(),
): (event: ChatEvent, named?: { forumId: string; title: string }) => void {
  const { client, userId, generation } = deps;
  // Once for a burst, never on a phone (its notifications sound as the
  // device is set) and never into a deafened call. And once for all
  // windows of the account: one in front and one in the background may
  // both want the cue of one message (`turn`).
  const cue = () => {
    const device = deps.device();
    if (device.mobile || device.deafened || !deps.holds()) return;
    if (memory.sound.take("", deps.now())) deps.turn(deps.sound);
  };
  return (event, named) => {
    if (!deps.holds() || !event.c) return;
    const dm = isDmTopic(event.s, event.c);
    const known = dm
      ? undefined
      : postOf(client, { userId, generation }, event);
    // An open post that is not followed raises nothing by itself.
    if (!named && known && !known.following) return;
    const post = named ?? known;
    const announced = announcedMessage(event, userId);
    if (!announced) return;
    const { message } = announced;
    if (!memory.first(event.c, announced.key)) return;
    const device = deps.device();
    const own = message.author.id === userId;
    // Someone blocked raises nothing, not even a mention (#565).
    if (!own && blocksAuthor(client, userId, generation, message.author.id))
      return;
    // Level and mute of the conversation (#242), from the unread rows.
    // A conversation too new for a row yet follows its own setting, its
    // category's and its server's, as the row would (#276).
    const unread = client
      .getQueryData<ReadState[]>(readKey({ userId, generation }))
      ?.find((current) => current.channel_id === event.c);
    const row =
      unread ??
      conversationSetting(
        client.getQueryData<NotificationSetting[]>(
          settingsKey({ userId, generation }),
        ),
        post?.forumId ?? event.c,
        dm
          ? null
          : readPlace(
              client,
              { userId, generation },
              event.s,
              post?.forumId ?? event.c,
            ),
        deps.serverNow(),
      );
    // Where `@everyone` and `@here` are ignored, only a personal mention
    // counts (GEL-207); an edit that adds no other is no news. An `mp` frame
    // leaves out whom the message answers, but lists them as mentioned.
    const mentioned =
      !own &&
      ((named !== undefined && message.mentions.includes(userId)) ||
        countsAsMention(
          message,
          userId,
          row?.suppress_everyone ?? false,
          dm ? undefined : myRoles(client, userId, generation, event.s),
        ));
    if (event.t === "e" && !mentioned) return;
    // A reply in a post the account follows is wanted as one to its own
    // message is.
    const addressed = mentioned || (!own && post !== undefined);
    if (!wantsNotification(row, { dm, mentioned: addressed }, deps.serverNow()))
      return;
    const situation = {
      hidden: device.hidden,
      focused: device.focused,
      // An edit that mentions me anew is announced as a new message.
      type: "c" as const,
      own,
      channelId: event.c,
      viewingChannelId: device.viewingChannelId,
      // Replays older than the live delivery window do not generate a
      // burst. Measured on the server clock: a fast local clock must not
      // suppress every live notification.
      ageMs: deps.serverNow() - Date.parse(announced.at),
      doNotDisturb: device.doNotDisturb,
    };
    // Someone wrote to this account by name: where notifications are still
    // off, that is when they are missed (GEL-201).
    if (
      !own &&
      (dm || addressed) &&
      !situation.doNotDisturb &&
      situation.ageMs < LIVE_MESSAGE_MS
    )
      deps.addressed();
    // On the page of this voice channel, with its chat closed: the popup
    // is the preview over the stage, with a switch of its own (GEL-211).
    const popup = messagePopup(device.voiceChatPage, event.c, {
      messageToasts: device.toasts,
      voiceChatPreview: device.voiceChatPreview,
    });
    const decision = messageNotificationDecision({
      ...situation,
      toastEnabled: popup.enabled,
      desktopEnabled: device.desktop,
    });
    const elsewhere = deps.elsewhere(event.c);
    const sound = messageSoundInFront({
      ...situation,
      toast: decision.toast,
      dm,
      mentioned: addressed,
      openConversationSound: device.openConversationSound,
      announcedElsewhere: elsewhere !== null,
    });
    if (!decision.toast && !decision.desktop && !sound) return;
    if (sound) cue();
    if (!decision.toast && !decision.desktop) return;
    // Two servers may each have an #allgemein: the popup and the
    // notification say which one, in the same order (GEL-201, GEL-514).
    // A DM's author names it. The popup's one line may still clip both long
    // names.
    const label = placeLabel(client, { userId, generation }, event, dm, post);
    const names = conversationNames(client, userId, generation, event, dm);
    const preview = messagePreview(
      message,
      plainLine(message) ??
        readableMentions(
          plainText(message.content),
          names.members,
          names.roles,
          knownChannels(client, userId, generation),
          names.emoji,
        ),
    );
    const voiceChat =
      !dm && channelOf(client, userId, generation, event)?.kind === "voice";
    const looks = eventLooks(client, userId, generation, event, dm);
    const author = shownPerson(message.author, nicknamesOf(userId), looks);
    const unconfirmed =
      !dm &&
      contentHidden(
        client,
        { userId, generation },
        event,
        post?.forumId ?? event.c,
      );
    if (decision.toast)
      deps.toast({
        // On its stage, with the chat closed: the preview there.
        stage: popup.place === "stage",
        voiceChat,
        channelId: event.c,
        serverId: event.s,
        dm,
        channelLabel: label,
        // As the viewer sees the author: their nickname for them (GEL-313),
        // else, in a server, the author's there (GEL-91).
        ...(unconfirmed
          ? {
              author: translate(chat, "notify.newMessage"),
              hidden: true,
              preview: "",
            }
          : {
              author: notifiedName(message.author, author.name),
              authorId: message.author.id,
              authorAvatar: author.avatarUrl,
              mentioned,
              preview,
            }),
      });
    const now = deps.now();
    const pacing = memory.pacing;
    // Shown in front by another client, or the desktop app announces it.
    if (!decision.desktop || elsewhere) return;
    const channelId = event.c;
    if (!pacing.take(channelId, now)) {
      // Too close to the conversation's last notification to show: the
      // next one says that it came.
      memory.missed.set(channelId, (memory.missed.get(channelId) ?? 0) + 1);
      return;
    }
    const missed = memory.missed.get(channelId) ?? 0;
    memory.missed.delete(channelId);
    void deps
      .notify(
        {
          // The in-app toast above stays as it is: it shows on an open
          // page, never on a locked screen.
          ...messageNotificationText(
            client,
            { userId, generation },
            {
              // As a push names them: never by the viewer's own
              // nickname, in a server by the author's there (GEL-91).
              author: notifiedName(
                message.author,
                displayName(message.author, new Map(), looks),
              ),
              // A group's author does not name it: titled like a
              // channel, with the group as the place (GEL-311).
              dm:
                dm &&
                listedConversation(client, userId, generation, event.c)
                  ?.kind !== "group",
              mentioned,
              label,
              preview,
              unconfirmed,
            },
          ),
          channelId,
          messageId: message.id,
          createdAt: announced.at,
          path: conversationPath(dm, event.s, channelId, voiceChat),
          user: userId,
          icon: unconfirmed ? null : author.avatarUrl,
          counted: true,
          missed,
        },
        () => {
          if (deps.holds()) deps.open(dm, event.s, channelId, voiceChat);
        },
      )
      .then((shown) => {
        // Read in another window instead of announced. Should that window
        // be gone a second later, the next message is not held back.
        if (shown === "viewed") pacing.giveBack(channelId, now);
        // A phone's notification sounds as the device is set. On a
        // desktop it is silent; this window showed it, so it plays the
        // cue.
        if (shown === "worker" || shown === "page") cue();
      });
  };
}

/** Toast + optional desktop notification for creates in another chat. */
export function useMessageToastsBridge(): void {
  const client = useQueryClient();
  // Keeps the settings cached for a channel without an unread row yet.
  useNotificationSettings();
  // Whether notifications show the message at all (#268).
  useNotificationPrivacy();
  // Keeps the block list cached: blocked authors raise nothing (#565).
  useBlocks();
  const navigate = useNavigate();
  const me = useSession((s) => s.user?.id);
  // A voice channel whose chat is closed shows no conversation: its
  // messages are announced like those of any other channel (GEL-211).
  const viewingChannelId = useViewedConversation(
    useParams({ strict: false }).channelId,
  );
  // Asked when a message arrives: moving to another conversation needs no
  // new listener.
  const viewing = useRef(viewingChannelId);
  useLayoutEffect(() => {
    viewing.current = viewingChannelId;
  }, [viewingChannelId]);
  // An account takes its notifications with it. A window that only just
  // learns who is signed in closes nothing: they belong to all windows.
  useEffect(() => {
    if (me) return () => void closeMessageNotifications({ user: me });
  }, [me]);
  useEffect(() => {
    if (me && viewingChannelId)
      return silenceWhileViewing(me, viewingChannelId);
  }, [me, viewingChannelId]);
  const deliveries = useRef<{
    userId: string;
    generation: number;
    memory: MessageNoticeMemory;
  } | null>(null);

  useEffect(() => {
    const userId = me;
    if (!userId) return;
    const generation = scopeGeneration();
    if (
      deliveries.current?.userId !== userId ||
      deliveries.current.generation !== generation
    )
      deliveries.current = {
        userId,
        generation,
        memory: createMessageNoticeMemory(),
      };
    const stamp = { userId, generation };
    const announce = createMessageNotices(
      {
        client,
        userId,
        generation,
        holds: () => stampHolds(stamp),
        now: Date.now,
        serverNow,
        device: () => {
          const settings = useMediaSettings.getState();
          return {
            toasts: settings.messageToasts,
            voiceChatPreview: settings.voiceChatPreview,
            voiceChatPage: useVoiceChatState.getState().page,
            desktop: settings.desktopNotify,
            openConversationSound: settings.openConversationSound,
            hidden: typeof document !== "undefined" && document.hidden,
            focused: typeof document === "undefined" || document.hasFocus(),
            viewingChannelId: viewing.current,
            doNotDisturb: isDoNotDisturb(),
            mobile: useInstallation.getState().mobile,
            deafened: useVoice.getState().deafened,
          };
        },
        elsewhere: announcedElsewhere,
        toast: (toast) => useMessageToasts.getState().push(toast),
        notify: showMessageNotification,
        sound: playMessageSound,
        turn: (play) => void oneCue(userId, play),
        open: (dm, serverId, channelId, voiceChat) => {
          window.focus();
          if (dm) {
            void navigate({ to: "/d/$channelId", params: { channelId } });
          } else {
            if (voiceChat) askForVoiceChat(channelId);
            void navigate({
              to: "/s/$serverId/c/$channelId",
              params: { serverId, channelId },
            });
          }
        },
        addressed: () => offerNotifications(userId),
      },
      deliveries.current.memory,
    );
    const gateway = getGateway();
    const stops = [
      gateway.onEvent((event) => announce(event)),
      gateway.onAccount((frame) => {
        if (frame.op !== "mp" || !isMessage(frame.d)) return;
        announce(mentionEvent(frame.s, frame.d, userId), {
          forumId: frame.c,
          title: frame.t,
        });
      }),
    ];
    return () => {
      for (const stop of stops) stop();
    };
  }, [client, me, navigate]);
}
