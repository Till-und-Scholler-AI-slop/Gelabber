// Voice channel body: join is a local state flip, ICE runs afterwards.
// Camera and screen tiles render local streams immediately; SFU publish
// is background work and never rides the chat socket.
//
// On the channel's page, every picture in the call gets a tile of its own
// on the stage, and the tiles together fill it; the people without a
// camera line up under it (Raster). In Fokus one picture fills the stage
// over a row of the others and the people; it is the view while someone
// else is live, unless the user picked one in this call. Kino (K, Esc)
// gives that picture the window but for the call bar, and the stage in full
// screen gives the Raster the whole screen. In a call of two or
// more without pictures the people fill the stage as tiles of the same
// grid; a phone whose tiles would be too small keeps the cards. Instead
// they may sit in a room (Raum, RoomView), for whoever picks it. A Live is
// watched in the room: outside it, the room only says who is live.
//
// GEL-180: each person shapes the stage for themselves. A camera hidden for
// them leaves its owner among the people without one; the own picture and
// the people without any can be left out, which a line under the stage says.
//
// GEL-322: the call of a direct message or a group is drawn here too, from
// `conversationPlace`. It has no room view, status, invite or ring of its
// own; under the people it says how those it calls answer.

import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { auth as authCatalog } from "../i18n/catalogs/auth.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { nameStyle, PLAIN_NAME } from "../people/nameStyle.ts";
import { can } from "../servers/permissions.ts";
import { mayModerate } from "../servers/roles.ts";
import { usePreview } from "../servers/preview.ts";
import { holdSentence, useActiveHold } from "../servers/timeout.ts";
import type { ServerDetail } from "../servers/types.ts";
import { InviteDialog } from "../components/InviteDialog.tsx";
import { MemberProfileDialog } from "../components/MemberProfileDialog.tsx";
import { UserProfileDialog } from "../components/UserProfileDialog.tsx";
import { isDmTopic } from "../messages/notify.ts";
import {
  CameraIcon,
  HeadsetIcon,
  HeadsetOffIcon,
  MicIcon,
  MicOffIcon,
  SpeakerIcon,
  TheaterExitIcon,
  TheaterIcon,
  UsersIcon,
} from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useMediaQuery } from "../components/useMediaQuery.ts";
import { setMemberPanelVideo } from "../components/memberPanelState.ts";
import {
  setVoiceChatKino,
  useVoiceChatKinoLeave,
} from "../components/voiceChatState.ts";
import { useSession } from "../auth/session.ts";
import {
  toggleDeafen,
  toggleMute,
  toggleStartMute,
  useVoice,
  toggleSourceWatch,
} from "./session.ts";
import {
  EMPTY_LIVE_PEOPLE,
  EMPTY_OCCUPANCY,
  EMPTY_WATCHES,
  useVoiceRoster,
  type VoiceFlags,
} from "./roster.ts";
import { CalledPeople } from "./CalledPeople.tsx";
import { CallLine, CallStatusDialog } from "./CallStatus.tsx";
import { canJoinVoice, joinChannel } from "./joinChannel.ts";
import { useSpeakingUsers } from "./speaking.ts";
import { VoiceTile, WatchStrip } from "./VoiceTile.tsx";
import { LiveWatchCount } from "./LiveWatchers.tsx";
import { Participant } from "./Participant.tsx";
import { MicrophoneTest } from "./MicrophoneTest.tsx";
import { QuickCallSettingsButton } from "./QuickCallSettings.tsx";
import { RingDialog } from "./RingDialog.tsx";
import { RoomView } from "./RoomView.tsx";
import { takeSeat } from "./roomSeat.ts";
import { roomSummary, stageFacts } from "./roomSummary.ts";
import { StageViewMenu } from "./StageViewMenu.tsx";
import {
  focusOf,
  focusRects,
  fullscreenMutes,
  kinoKey,
  modalOpen,
  typingIn,
  kinoRects,
  panFor,
  peopleStageFits,
  personTile,
  placeStyle,
  rasterOrder,
  rasterRects,
  roomRects,
  roomSeats,
  stagePeople,
  type Rect,
  type StageKind,
} from "./stage.ts";
import {
  STAGE_VIEWS,
  choicesFor,
  chooseRoom,
  chooseView,
  pinPicture,
  stageViewFor,
  useStageChoices,
  type PictureView,
  type StageView,
} from "./stageView.ts";
import { useMediaSettings } from "./settings.ts";
import { pushToTalkBinding } from "./shortcuts.ts";
import { keptOut } from "./userLimit.ts";
import { showsMuted } from "./voiceStore.ts";
import {
  callInAfkChannel,
  channelTalk,
  micLockHint,
  voicePolicy,
} from "./voicePolicy.ts";
import { hiddenCameras, useUserVolumes } from "./userVolume.ts";
import { useWake } from "./useWake.ts";
import { placeVoices } from "./voicePlaces.ts";
import { watchersOf } from "./watchers.ts";
import "./room.css";

type StageTile = {
  id: string;
  kind: StageKind;
  /** The track of a Live: a screen. */
  source?: "s";
  userId: string;
  stream: MediaStream | null;
  name: string;
  mirror?: boolean;
  speaking?: boolean;
};

/** What a person's card shows of their microphone and headset. */
type PersonFlags = Omit<VoiceFlags, "channelId">;

/** Empty seats before joining while nobody is in the room; with people
 * in it, one. */
const FREE_SEATS_EMPTY = 3;

export function VoiceRoom({
  server,
  channelId,
  channelName,
  title,
  hint,
  actions,
}: {
  server: ServerDetail;
  channelId: string;
  channelName: string;
  /** The channel page's header: the room draws it, since in the call it
   * carries the room's facts, its view and Kino. `hint` (the Live pill)
   * shows only outside this call; `actions` sit at its right end. */
  title?: ReactNode;
  hint?: ReactNode;
  actions?: ReactNode;
}) {
  const t = useT(texts);
  const tr = useT(rolesCatalog);
  const ta = useT(authCatalog);
  // A timeout (GEL-113), rules not accepted yet (GEL-160) or a waiting
  // period (GEL-157) says so in place of "Beitreten".
  const hold = useActiveHold(server);
  const preview = usePreview(server.id) !== null;
  /** In a role preview: whether the role itself may join. */
  const roleJoins = preview && can(server, "join_voice");
  const voice = useVoice();
  const user = useSession((s) => s.user);
  const me = user?.id;
  const roster = useVoiceRoster(
    (s) => s.byServer[server.id] ?? EMPTY_OCCUPANCY,
  );
  const livePeople = useVoiceRoster(
    (s) => s.live[server.id]?.[channelId] ?? EMPTY_LIVE_PEOPLE,
  );
  const watches = useVoiceRoster(
    (s) => s.watches[server.id]?.[channelId] ?? EMPTY_WATCHES,
  );
  const here =
    voice.status === "joined" &&
    voice.serverId === server.id &&
    voice.channelId === channelId;
  // Nor does a full channel offer it (GEL-158).
  const channel = server.channels.find((c) => c.id === channelId);
  const conversation = isDmTopic(server.id, channelId);
  const full = Boolean(channel && me && keptOut(server, channel, roster, me));
  const allowed = canJoinVoice(server) && !hold && !full;
  const speakingUsers = useSpeakingUsers(server.id, channelId);
  const roomKey = `${server.id}/${channelId}`;
  const [testingMicrophone, setTestingMicrophone] = useState<string | null>(
    null,
  );
  const [profile, setProfile] = useState<{
    serverId: string;
    memberId: string;
  } | null>(null);
  const [inviting, setInviting] = useState(false);
  const [settingStatus, setSettingStatus] = useState(false);
  const [ringing, setRinging] = useState(false);
  const choices = useStageChoices((state) => choicesFor(state, roomKey));
  const pinned = choices.pinned;
  // A phone keeps its column of pictures; Fokus and its row are for wider
  // screens.
  const narrow = useMediaQuery("(max-width: 640px)");
  const members = new Map(
    server.members.map((member) => [member.user_id, member]),
  );
  const occupants = Object.entries(roster).filter(
    ([id, flags]) => flags.channelId === channelId && (id !== me || here),
  );

  // Local join is immediate, before the server roster echo arrives.
  if (here && me && !occupants.some(([id]) => id === me)) {
    occupants.push([
      me,
      {
        channelId,
        muted: showsMuted(voice),
        deafened: voice.deafened,
        modMuted: voice.modMuted,
        modDeafened: voice.modDeafened,
      },
    ]);
  }

  const onJoin = () => {
    if (!allowed) return;
    setTestingMicrophone(null);
    joinChannel(server, { id: channelId, name: channelName });
  };
  const openProfile = (memberId: string) =>
    setProfile({ serverId: server.id, memberId });

  /** A name without "(du)". */
  const plainName = (id: string) =>
    members.get(id)?.name ??
    (id === me ? (user?.name ?? t("names.you")) : t("people.member"));
  const nameOf = (id: string) =>
    id === me
      ? t("people.you", {
          name: members.get(id)?.name ?? user?.name ?? t("names.you"),
        })
      : (members.get(id)?.name ?? t("people.member"));
  const hideOwnPicture = useMediaSettings((s) => s.hideOwnPicture);
  const onlyWithPicture = useMediaSettings((s) => s.onlyWithPicture);
  /** The own camera sends, and the stage leaves its picture out. */
  const ownPictureHidden = here && voice.camera && hideOwnPicture;
  const shares: StageTile[] = [];
  const cameras = new Map<string, StageTile>();
  const hiddenHere = new Set(
    useUserVolumes((s) => hiddenKey(s.users)).split(" "),
  );
  /** Who sends a camera that is hidden here. */
  const hiddenSenders = new Set<string>();
  const speaks = (id: string, flags: PersonFlags) =>
    speakingUsers[id] === true &&
    !(id === me && here
      ? showsMuted(voice) || voice.deafened || voice.modMuted
      : flags.muted || flags.deafened || flags.modMuted);
  // Pictures only inside: a Live is watched in the room.
  for (const [id, flags] of here ? occupants : []) {
    const pubs = voice.participants[id]?.pubs ?? [];
    const self = id === me;
    const name = nameOf(id);
    const cameraOn = self ? voice.camera : pubs.includes("v");
    const screen = self ? voice.sharing : pubs.includes("s");
    if (screen) {
      const stream = self ? voice.localScreen : voice.remote[id]?.s;
      shares.push({
        id: `${id}-s`,
        kind: "live",
        source: "s",
        userId: id,
        stream: stream ?? null,
        name: t("room.liveTile", { name }),
      });
    }
    if (cameraOn && !self && hiddenHere.has(id)) hiddenSenders.add(id);
    else if (cameraOn && !(self && hideOwnPicture)) {
      cameras.set(id, {
        id: `${id}-v`,
        kind: "camera",
        userId: id,
        stream: self ? voice.localCamera : (voice.remote[id]?.v ?? null),
        name,
        mirror: self,
        speaking: speaks(id, flags),
      });
    }
  }
  // Whoever went live first stays first, and in front in Fokus, when
  // another goes live.
  const order = Object.keys(livePeople);
  const rank = (tile: StageTile) => {
    const at = order.indexOf(tile.userId);
    return at === -1 ? order.length : at;
  };
  shares.sort((a, b) => rank(a) - rank(b));
  const isLive = (id: string) =>
    Boolean(livePeople[id]) ||
    shares.some((tile) => tile.userId === id) ||
    (id === me && here && voice.sharing);

  const sourceProps = (tile: StageTile) => {
    if (!tile.source) return {};
    const kind = tile.source;
    if (tile.userId === me && here) {
      const status = voice.sourceAudio.s;
      // The reason stands next to the call controls.
      return {
        sourceAudioNotice:
          status === "unavailable"
            ? t("room.soundNotShared")
            : status === "ended"
              ? t("room.soundEnded")
              : status === "sharing"
                ? t("room.soundSharing")
                : undefined,
        sourceAudioOn: status === "sharing",
      };
    }
    if (here && voice.sourceWatchSupported)
      return {
        sourceWatch: {
          watching: voice.sourceSubscriptions[tile.userId]?.[kind] === true,
          toggle: () => toggleSourceWatch(tile.userId, kind),
          owner: tile.userId,
          ownerName: plainName(tile.userId),
        },
      };
    return {};
  };

  const togglePin = (id: string) =>
    pinPicture(roomKey, pinned === id ? null : id);
  // A stage of its own while any picture runs.
  const pictures = [...shares, ...cameras.values()];
  const staged = pictures.length > 0;
  useEffect(() => {
    setMemberPanelVideo(staged);
    return () => setMemberPanelVideo(false);
  }, [staged]);
  const [stageRef, stageSize] = useBoxSize<HTMLUListElement>(staged);
  // Beside the chat the stage can be as narrow as a phone's while the
  // window is not (design review F16): its header measures itself and,
  // as narrow, shows the view and Kino as one menu named after the view
  // (GEL-512), and the facts under it.
  const [headerRef, headerSize] = useBoxSize<HTMLElement>(staged);
  const shrunk =
    !narrow && headerSize !== null && headerSize.width <= COMPACT_HEADER;
  const compact = narrow || shrunk;
  // Kino: the stage takes the window but for the call bar. A desktop's,
  // and only while pictures run here.
  const roomy = !useMediaQuery("(max-width: 800px)");
  const canKino = staged && roomy;
  const [kinoOn, setKino] = useState(false);
  if (kinoOn && !canKino) setKino(false);
  const kino = kinoOn && canKino;
  const [awake, wake] = useWake(false);
  const kinoButton = useRef<HTMLButtonElement>(null);
  const kinoExit = useRef<HTMLButtonElement>(null);
  /** Where the focus goes once Kino has changed: its way out after the
   * button, the button after the way out. */
  const refocus = useRef(false);
  const enterKino = (byButton: boolean) => {
    refocus.current = byButton;
    wake();
    setKino(true);
  };
  const leaveKino = () => {
    const active = document.activeElement;
    refocus.current =
      active === null ||
      active === document.body ||
      Boolean(stageRef.current?.closest(".voice-room")?.contains(active));
    setKino(false);
  };
  // The chat opened in Kino (its preview, C): the stage comes back, and
  // the focus stays with the chat.
  useVoiceChatKinoLeave(() => {
    refocus.current = false;
    setKino(false);
  });
  const roomRef = useRef<HTMLElement>(null);
  const fullscreen = useFullscreenWithin(roomRef);
  const optionsButton = useRef<HTMLButtonElement>(null);
  const enterFull = () => {
    setKino(false);
    wake();
    // Refused by a policy of the page: the stage stays as it is.
    void roomRef.current?.requestFullscreen().catch(() => {});
  };
  const leaveFull = () => {
    if (document.fullscreenElement)
      void document.exitFullscreen().catch(() => {});
  };
  const wasFull = useRef(false);
  useEffect(() => {
    if (fullscreen === wasFull.current) return;
    wasFull.current = fullscreen;
    // The menu that asked for it is out of sight: the stage has the keys.
    if (fullscreen) roomRef.current?.focus({ preventScroll: true });
    else
      (optionsButton.current ?? kinoButton.current)?.focus({
        preventScroll: true,
      });
  }, [fullscreen]);
  // The last picture ended, or the call did: nothing is left to fill it.
  useEffect(() => {
    if (fullscreen && !staged) leaveFull();
  }, [fullscreen, staged]);
  const onKinoKey = useEffectEvent((event: KeyboardEvent) => {
    if (fullscreen) return;
    const settings = useMediaSettings.getState();
    const action = kinoKey(
      event,
      kino,
      settings.voiceInput === "ptt"
        ? pushToTalkBinding(settings.shortcuts)
        : null,
    );
    if (!action || typingIn(event.target) || modalOpen()) return;
    event.preventDefault();
    if (action === "leave" || kino) leaveKino();
    else enterKino(false);
  });
  useEffect(() => {
    if (!canKino) return;
    const onKey = (event: KeyboardEvent) => onKinoKey(event);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [canKino]);
  useEffect(() => {
    if (!kino) return;
    // The shell's rail, sidebar, header and member list make way (room.css),
    // and the channel's chat with them.
    document.documentElement.dataset.kino = "";
    setVoiceChatKino(true);
    return () => {
      delete document.documentElement.dataset.kino;
      setVoiceChatKino(false);
    };
  }, [kino]);
  useEffect(() => {
    if (!refocus.current) return;
    refocus.current = false;
    (kino ? kinoExit : kinoButton).current?.focus({ preventScroll: true });
  }, [kino]);
  const view: PictureView = narrow
    ? "raster"
    : stageViewFor(
        choices.view,
        shares.some((tile) => tile.userId !== me),
      );
  const focus =
    !fullscreen && (view === "fokus" || kino)
      ? focusOf(shares, [...cameras.values()], pinned, me)
      : null;
  const ordered = rasterOrder(shares, [...cameras.values()], pinned);
  // Fokus: the picture in front, the others and then the people without a
  // camera in the row under it.
  const strip = ordered.filter((tile) => tile !== focus);
  // The own hidden picture leaves no chip either: the line under the stage
  // says that the camera sends.
  const people = stagePeople(
    occupants.filter(
      ([id]) => !cameras.has(id) && !(id === me && ownPictureHidden),
    ),
    ([id]) => shares.some((tile) => tile.userId === id),
    staged && onlyWithPicture,
  );
  const stripPeople = focus ? people.shown : [];
  // The row says who watches the Live in front; a camera in front, nobody.
  const watchingFocus = new Set(
    focus?.kind === "live"
      ? watchersOf({
          owner: focus.userId,
          channelId,
          occupancy: Object.fromEntries(occupants),
          watches,
          me,
          myWatches: voice.sourceSubscriptions,
        }).watching
      : [],
  );
  const layout = !stageSize
    ? null
    : kino
      ? kinoRects(
          [
            ...strip.map(() => "picture" as const),
            ...stripPeople.map(() => "person" as const),
          ],
          stageSize.width,
          stageSize.height,
        )
      : focus
        ? focusRects(
            strip.length + stripPeople.length,
            stageSize.width,
            stageSize.height,
          )
        : {
            focus: null,
            strip: rasterRects(
              ordered.length,
              stageSize.width,
              stageSize.height,
            ),
          };
  const rectOf = (tile: StageTile) =>
    tile === focus
      ? layout?.focus
      : layout?.strip[(focus ? strip : ordered).indexOf(tile)];
  const placed = (tile: StageTile) => placeStyle(rectOf(tile));
  /** Where the stage puts a picture, for its classes. */
  const place = (tile: StageTile) =>
    tile === focus ? "is-focus" : focus ? "is-strip" : "";
  const bringForward = (tile: StageTile) =>
    focus && tile !== focus ? () => pinPicture(roomKey, tile.id) : undefined;
  const others = occupants
    .filter(([id]) => id !== me)
    .map(([id]) => members.get(id)?.name ?? t("people.someone"));
  const othersLive = occupants
    .filter(([id]) => id !== me && isLive(id))
    .map(([id]) => members.get(id)?.name ?? t("people.someone"));
  const elsewhere = voice.status === "joined" && !here;
  const freeSeats =
    here || !allowed ? 0 : occupants.length === 0 ? FREE_SEATS_EMPTY : 1;
  // In the call the header says who is there, or with pictures how many
  // and what runs; a phone keeps that line at the top of the room.
  const facts = !here
    ? null
    : staged
      ? stageFacts({
          people: occupants.length,
          cameras:
            cameras.size + hiddenSenders.size + (ownPictureHidden ? 1 : 0),
          lives: occupants.filter(([id]) => isLive(id)).length,
          conversation,
        })
      : roomSummary(others, { here, conversation });
  const mayInvite = can(server, "create_invites");
  // "Leute holen" (GEL-202).
  const mayRing = here && !preview && !conversation;
  // No pictures: the people may sit in the room (GEL-205), as long as it
  // has a seat for everyone.
  const seats =
    here && !staged && !conversation
      ? roomSeats(occupants.map(([id, { seat }]) => ({ id, seat })))
      : null;
  const roomStage = choices.room ? seats : null;
  // Or, with company, they fill the stage in the grid the pictures use.
  // Alone, the card and the invite stay.
  const peopleStage =
    here && !staged && (roomStage !== null || occupants.length >= 2);
  /** What the header offers, beside Kino. */
  const views: { view: StageView; offered: readonly StageView[] } | null =
    staged
      ? narrow
        ? null
        : { view, offered: ["raster", "fokus"] }
      : seats
        ? { view: roomStage ? "raum" : "raster", offered: ["raster", "raum"] }
        : null;
  const onView = (next: StageView) => {
    if (staged && next !== "raum") chooseView(roomKey, next);
    else chooseRoom(roomKey, next === "raum");
  };
  const [peopleRef, peopleSize] = useBoxSize<HTMLDivElement>(peopleStage);
  const peopleRects = peopleSize
    ? rasterRects(occupants.length, peopleSize.width, peopleSize.height)
    : [];
  // A phone's tiles below the floor: the cards, with the page scrolling.
  const peopleCards = narrow && !peopleStageFits(peopleRects);

  /** Where the stage shows each person, for "Räumlicher Klang" (GEL-194):
   * their camera, their own tile or their seat, else their Live; nobody off
   * the stage.
   * Null while it is closed or not measured: everyone keeps their place. */
  const places = ((): Record<string, number> | null => {
    if (!here) return null;
    const pans: Record<string, number> = {};
    if (staged) {
      if (!layout || !stageSize) return null;
      const put = (userId: string, rect: Rect | null | undefined) => {
        if (rect) pans[userId] = panFor(rect, stageSize.width);
      };
      // `pictures` has the Lives first: a later tile of the same person wins.
      for (const tile of pictures) put(tile.userId, rectOf(tile));
      stripPeople.forEach(([id], index) =>
        put(id, layout.strip[strip.length + index]),
      );
    } else if (peopleStage) {
      if (!peopleSize) return null;
      const { width, height } = peopleSize;
      const put = (id: string | null, rect: Rect | undefined) => {
        if (id && rect) pans[id] = panFor(rect, width);
      };
      if (roomStage) {
        const room = roomRects(roomStage.length, width, height);
        roomStage.forEach((id, seat) => put(id, room?.seats[seat]));
      } else if (!peopleCards) {
        occupants.forEach(([id], index) => put(id, peopleRects[index]));
      }
    }
    return pans;
  })();
  useEffect(() => {
    if (places)
      placeVoices(
        occupants.map(([id]) => id).filter((id) => id !== me),
        places,
      );
  });

  const person = (id: string, flags: PersonFlags) => {
    const camera = cameras.get(id);
    const member = members.get(id);
    return {
      id,
      member,
      // Colour and font; the role's icon is for messages, the member list
      // and the card (GEL-82).
      nameStyle: member
        ? { ...nameStyle(member, server), icon: null }
        : PLAIN_NAME,
      self: id === me,
      fallbackName: user?.name ?? t("names.you"),
      fallbackAvatar: id === me ? (user?.avatar_url ?? null) : null,
      muted: id === me && here ? showsMuted(voice) : flags.muted,
      deafened: id === me && here ? voice.deafened : flags.deafened,
      modMuted: (id === me && here ? voice.modMuted : flags.modMuted) ?? false,
      modDeafened:
        (id === me && here ? voice.modDeafened : flags.modDeafened) ?? false,
      // GEL-145: whom the viewer may moderate, as for kick and ban.
      moderation:
        member && me && id !== me && mayModerate(server, me, member)
          ? { server, channelId }
          : undefined,
      speaking: speaks(id, flags),
      media: isLive(id)
        ? t("live.badge")
        : camera || (id === me && ownPictureHidden)
          ? t("room.cameraOn")
          : null,
      cameraHidden: hiddenSenders.has(id),
      conversation,
      pinned,
      onTogglePin: togglePin,
      channelName,
      onProfile: openProfile,
    };
  };
  const flagsOf = new Map(occupants);
  const noFlags: PersonFlags = { muted: false, deafened: false };
  /** The people as cards: before joining, alone in the call, and on a
   * phone whose stage would be too small. */
  const cards = (
    <ul
      className="voice-room-participants"
      aria-label={t(conversation ? "call.participants" : "room.participants")}
    >
      {occupants.map(([id, flags]) => (
        <Participant key={id} {...person(id, flags)} camera={null} />
      ))}
      {Array.from({ length: freeSeats }, (_, seat) => (
        // A free seat is a way in for the pointer: it does what "Beitreten"
        // does. The keyboard and screen readers keep that one button; the
        // seats would only repeat its name.
        <li key={`seat-${seat}`} className="voice-room-seat" aria-hidden>
          <span className="voice-room-seat-circle" />
          <button
            type="button"
            tabIndex={-1}
            className="voice-room-seat-join"
            onClick={onJoin}
          >
            {t("room.join")}
          </button>
        </li>
      ))}
    </ul>
  );

  /** The way in: "Beitreten" with its toggles, the microphone test and
   * the quick settings, after a note when the call runs elsewhere. In the
   * room without pictures it comes before the cards, so it stays where it
   * is however the cards wrap, beside the chat too (design review F21,
   * GEL-512). Inside the call, the only place with pictures, it is
   * empty. */
  const joinRow = (
    <>
      {!here && allowed && elsewhere ? (
        <p className="voice-room-muted voice-room-switch-note">
          {voice.channelName
            ? t("room.switchNote", { channel: voice.channelName })
            : t("room.switchNoteUnnamed")}
        </p>
      ) : null}
      {!here ? (
        <div className="voice-room-actions">
          {allowed ? (
            <Button
              variant="primary"
              size="lg"
              icon={<SpeakerIcon size={20} />}
              onClick={onJoin}
              className="voice-room-join"
            >
              {elsewhere ? t("room.switchHere") : t("room.join")}
            </Button>
          ) : preview ? (
            // A role preview joins nothing (GEL-110); the microphone's lock
            // beside it still says whether the role would speak.
            <p className="voice-room-muted voice-room-denied">
              {tr("preview.voice")}
              {roleJoins ? null : ` ${t("room.noPermission")}`}
            </p>
          ) : (
            <p className="voice-room-muted voice-room-denied">
              {hold
                ? holdSentence(hold)
                : full && canJoinVoice(server)
                  ? ta("error.channelFull")
                  : t("room.noPermission")}
            </p>
          )}
          {allowed || roleJoins ? (
            <JoinAudioToggles server={server} channelId={channelId} />
          ) : null}
          <IconButton
            variant="secondary"
            label={t("room.testMicrophone")}
            icon={<MicIcon size={18} />}
            onClick={() => setTestingMicrophone(roomKey)}
          />
          <QuickCallSettingsButton variant="secondary" />
        </div>
      ) : null}
    </>
  );

  /** What the stage leaves out: that the own camera sends although its
   * picture is hidden, and how many people without a picture are. */
  const leftOut =
    ownPictureHidden || people.hidden > 0 ? (
      <div className="voice-stage-left-out">
        {ownPictureHidden ? (
          <span
            className="voice-stage-camera-on"
            title={t("room.ownCameraOnHint")}
          >
            <CameraIcon size={14} />
            {t("room.cameraOn")}
          </span>
        ) : null}
        {people.hidden > 0 ? (
          <span>{t("room.peopleHidden", { count: people.hidden })}</span>
        ) : null}
      </div>
    ) : null;

  const callLine = (
    <CallLine
      server={server}
      channelId={channelId}
      onSetStatus={conversation ? undefined : () => setSettingStatus(true)}
    />
  );
  const room = (
    <section
      ref={roomRef}
      className="voice-room"
      aria-label={channelName}
      data-joined={here || undefined}
      data-stage={staged || (peopleStage ? "people" : undefined)}
      data-kino={kino || undefined}
      data-full={fullscreen || undefined}
      data-awake={((kino || fullscreen) && awake) || undefined}
      tabIndex={fullscreen ? -1 : undefined}
      onPointerMove={kino || fullscreen ? wake : undefined}
      onPointerDown={kino || fullscreen ? wake : undefined}
      onKeyDown={
        kino || fullscreen
          ? (event) => {
              wake();
              if (fullscreen && fullscreenMutes(event.nativeEvent)) {
                event.preventDefault();
                toggleMute();
              }
            }
          : undefined
      }
      onFocus={kino || fullscreen ? wake : undefined}
    >
      {kino || fullscreen ? null : here ? (
        compact ? (
          <p className="voice-room-summary">
            {facts}
            {callLine}
          </p>
        ) : null
      ) : (
        <p className="voice-room-summary">
          {roomSummary(others, { here, live: othersLive })}
        </p>
      )}
      {joinRow}
      {staged ? (
        <ul
          ref={stageRef}
          className="voice-stage"
          aria-label={t("room.stage")}
          data-view={fullscreen ? "raster" : view}
          data-measured={layout ? "" : undefined}
        >
          {/* One element per picture, in a fixed order: a place on the
              stage is a position, so a pin or another view never rebuilds
              a video. */}
          {pictures.map((tile) =>
            tile.kind === "live" ? (
              <li
                key={tile.id}
                className={`voice-stage-item ${place(tile)}`.trim()}
                style={placed(tile)}
              >
                <VoiceTile
                  {...sourceProps(tile)}
                  stream={tile.stream}
                  label={tile.name}
                  own={tile.userId === me}
                  picture={
                    tile.userId === me
                      ? undefined
                      : { userId: tile.userId, kind: "s" }
                  }
                  screen
                  liveCaption={{
                    name: nameOf(tile.userId),
                    watchers: (
                      <LiveWatchCount
                        serverId={server.id}
                        channelId={channelId}
                        channelName={channelName}
                        owner={tile.userId}
                        ownerName={plainName(tile.userId)}
                        own={tile.userId === me}
                        members={server.members}
                      />
                    ),
                  }}
                  spotlight={tile === focus}
                  pinned={pinned === tile.id}
                  onTogglePin={
                    fullscreen || (kino && tile === focus)
                      ? undefined
                      : () => togglePin(tile.id)
                  }
                  onSelect={bringForward(tile)}
                />
              </li>
            ) : (
              <Participant
                key={tile.id}
                {...person(tile.userId, flagsOf.get(tile.userId) ?? noFlags)}
                camera={tile}
                tile
                spotlight={tile === focus}
                pinnable={!fullscreen && !(kino && tile === focus)}
                onSelect={bringForward(tile)}
                className={`voice-stage-item ${place(tile)}`.trim()}
                style={placed(tile)}
              />
            ),
          )}
          {stripPeople.map(([id, flags], index) => (
            <Participant
              key={id}
              {...person(id, flags)}
              camera={null}
              strip={{ live: isLive(id), watching: watchingFocus.has(id) }}
              className="voice-stage-item is-strip"
              style={placeStyle(layout?.strip[strip.length + index])}
            />
          ))}
        </ul>
      ) : null}
      {kino ? (
        <div className="voice-kino-bar">
          <button
            ref={kinoExit}
            type="button"
            className="voice-kino-chip voice-kino-exit"
            aria-keyshortcuts="Escape"
            onClick={leaveKino}
          >
            <TheaterExitIcon size={15} />
            {t("room.leaveCinema")}
            <kbd aria-hidden="true">{t("room.escKey")}</kbd>
          </button>
          {focus ? (
            <span className="voice-kino-chip voice-kino-label">
              {focus.kind === "live" ? (
                <span className="voice-kino-live">{t("live.badge")}</span>
              ) : null}
              <strong>{nameOf(focus.userId)}</strong>
              <span className="voice-kino-place">· {channelName}</span>
            </span>
          ) : null}
        </div>
      ) : null}
      {staged ? (
        !focus && people.shown.length > 0 ? (
          <ul
            className="voice-room-participants voice-stage-people"
            aria-label={t("room.withoutCamera")}
          >
            {people.shown.map(([id, flags]) => (
              <Participant key={id} {...person(id, flags)} camera={null} />
            ))}
          </ul>
        ) : null
      ) : peopleStage ? (
        <div ref={peopleRef} className="voice-people">
          {roomStage ? (
            <RoomView
              seats={roomStage}
              size={peopleSize}
              me={me}
              person={(id, seat) => (
                <Participant
                  key={id}
                  {...person(id, flagsOf.get(id) ?? noFlags)}
                  camera={null}
                  fill={seat ? { avatar: seat.avatar, small: true } : undefined}
                  className={seat ? "voice-stage-item" : undefined}
                  style={placeStyle(seat?.rect)}
                />
              )}
              onTake={(seat) => takeSeat(server.id, channelId, seat)}
            />
          ) : peopleCards ? (
            cards
          ) : (
            <ul
              className="voice-stage"
              aria-label={t("room.stage")}
              data-view="people"
              data-measured={peopleSize ? "" : undefined}
            >
              {occupants.map(([id, flags], index) => {
                const rect = peopleRects[index];
                return (
                  <Participant
                    key={id}
                    {...person(id, flags)}
                    camera={null}
                    fill={personTile(rect?.height ?? 0)}
                    className="voice-stage-item"
                    style={placeStyle(rect)}
                  />
                );
              })}
            </ul>
          )}
        </div>
      ) : occupants.length > 0 || freeSeats > 0 ? (
        cards
      ) : null}
      {leftOut}
      {conversation && here && !kino && !fullscreen ? (
        <CalledPeople place={server} />
      ) : null}
      {fullscreen ? (
        <WatchStrip
          label={channelName}
          joined={here}
          streamSound={shares.some(
            (tile) => voice.sourceSubscriptions[tile.userId]?.s,
          )}
          viewOwner={undefined}
          hasMenu={false}
          autoFocus={false}
          onStopWatching={undefined}
          onExit={leaveFull}
        />
      ) : null}
      {conversation ? null : (
        <>
          <CallStatusDialog
            serverId={server.id}
            channelId={channelId}
            open={settingStatus}
            onClose={() => setSettingStatus(false)}
          />
          <InviteDialog
            server={server}
            open={inviting}
            onClose={() => setInviting(false)}
          />
          <RingDialog
            server={server}
            channelId={channelId}
            open={ringing && mayRing}
            onClose={() => setRinging(false)}
            onInvite={
              mayInvite
                ? () => {
                    setRinging(false);
                    setInviting(true);
                  }
                : undefined
            }
          />
        </>
      )}
      {profile?.serverId !== server.id ? null : conversation ? (
        <UserProfileDialog
          userId={profile.memberId}
          known={
            members.get(profile.memberId) ?? {
              name: nameOf(profile.memberId),
              avatar_url: null,
            }
          }
          open
          onClose={() => setProfile(null)}
        />
      ) : (
        <MemberProfileDialog
          server={server}
          memberId={profile.memberId}
          onClose={() => setProfile(null)}
        />
      )}
      {testingMicrophone === roomKey ? (
        <MicrophoneTest
          key={`${server.id}/${channelId}`}
          onClose={() => setTestingMicrophone(null)}
        />
      ) : null}
    </section>
  );
  return (
    <>
      <header
        ref={headerRef}
        className={`lr-channel-header${shrunk ? " is-compact" : ""}`}
      >
        {title}
        {here ? null : hint}
        {facts && !compact ? (
          <>
            <p className="voice-header-facts">{facts}</p>
            {callLine}
          </>
        ) : null}
        <span className="lr-channel-header-spacer" />
        {mayRing ? (
          compact ? (
            <IconButton
              label={t("ring.open")}
              icon={<UsersIcon size={18} />}
              onClick={() => setRinging(true)}
            />
          ) : (
            <button
              type="button"
              className="voice-stage-kino"
              onClick={() => setRinging(true)}
            >
              <UsersIcon size={15} />
              <span className="voice-stage-label">{t("ring.open")}</span>
            </button>
          )
        ) : null}
        {views && !compact ? (
          <ChipGroup
            label={t("room.viewLabel")}
            className="voice-stage-views"
            value={views.view}
            onChange={onView}
            options={views.offered.map((value) => {
              const { label, Icon } = STAGE_VIEWS[value];
              return {
                value,
                label: (
                  <>
                    <Icon size={15} />
                    <span className="voice-stage-label">{t(label)}</span>
                  </>
                ),
              };
            })}
          />
        ) : null}
        {canKino && !shrunk ? (
          <button
            ref={kinoButton}
            type="button"
            className="voice-stage-kino"
            aria-keyshortcuts="K"
            title={t("room.cinemaTitle")}
            onClick={() => enterKino(true)}
          >
            <TheaterIcon size={15} />
            <span className="voice-stage-label">{t("room.cinema")}</span>
          </button>
        ) : null}
        {staged || ownPictureHidden || (views && compact) ? (
          <StageViewMenu
            views={
              views && compact
                ? {
                    ...views,
                    onView,
                    onKino: canKino ? () => enterKino(true) : null,
                  }
                : null
            }
            onFullscreen={staged && mayFullscreen() ? enterFull : null}
            kino={kino}
            button={staged && shrunk ? kinoButton : optionsButton}
          />
        ) : null}
        {actions}
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto">{room}</div>
    </>
  );
}

/** Whose cameras are hidden here as one string, so that a volume's change
 * draws no room again. */
const hiddenKey = (users: Parameters<typeof hiddenCameras>[0]) =>
  hiddenCameras(users).join(" ");

/** Whether an element may have the whole screen: not on an iPhone, nor where
 * the page around this one keeps it. */
const mayFullscreen = () =>
  typeof document !== "undefined" && document.fullscreenEnabled === true;

/** Whether `ref`'s element has the whole screen, also while one of its
 * pictures has it on top. */
function useFullscreenWithin(ref: RefObject<HTMLElement | null>): boolean {
  const [full, setFull] = useState(false);
  useEffect(() => {
    const update = () => setFull(ref.current?.matches(":fullscreen") === true);
    document.addEventListener("fullscreenchange", update);
    return () => document.removeEventListener("fullscreenchange", update);
  }, [ref]);
  return full;
}

/** A stage header this wide or narrower shows its view and Kino as one
 * menu (`StageViewMenu`), and the facts under it: the phone's breakpoint,
 * for a stage that the chat beside it makes as narrow. */
const COMPACT_HEADER = 640;

/** The element's size in CSS pixels while `active`, followed as it
 * changes; null before the first measure. */
/** Beside "Beitreten" (GEL-114): the microphone and headset the call starts
 * with, as this device keeps them; in a call elsewhere, that call's, which a
 * switch keeps, except the AFK channel's mute (GEL-198). The call bar's names, icons and rule. Where the server
 * (GEL-84) or the channel (GEL-92) lets the user only listen, the
 * microphone shows muted and locked, as both do while a moderator muted or
 * deafened the user in the call (GEL-145). */
function JoinAudioToggles({
  server,
  channelId,
}: {
  server: ServerDetail;
  channelId: string;
}) {
  const t = useT(texts);
  const chosen = useMediaSettings((s) => s.voiceInput);
  const policy = voicePolicy(server, chosen, channelTalk(server, channelId));
  const joined = useVoice((s) => s.status === "joined");
  const modMuted = useVoice((s) => s.modMuted) && joined;
  const modDeafened = useVoice((s) => s.modDeafened) && joined;
  const testMuted = useVoice((s) => s.testMuted) && joined;
  const mayspeak = policy.speak && !modMuted && !testMuted;
  const lockHint = micLockHint(policy, modMuted);
  const callMuted = useVoice((s) => s.muted || s.deafened);
  const callDeafened = useVoice((s) => s.deafened);
  const keptMuted = useMediaSettings((s) => s.joinMuted || s.joinDeafened);
  const keptDeafened = useMediaSettings((s) => s.joinDeafened);
  const inAfk = useVoice(callInAfkChannel);
  const micOff = joined && !inAfk ? callMuted : keptMuted;
  const deafened = joined ? callDeafened : keptDeafened;
  return (
    <>
      {mayspeak ? (
        <IconButton
          variant="secondary"
          label={t("controls.mute")}
          pressed={micOff}
          title={t(micOff ? "controls.unmute" : "controls.mute")}
          icon={micOff ? <MicOffIcon size={18} /> : <MicIcon size={18} />}
          onClick={() => toggleStartMute()}
          className="voice-room-join-toggle"
        />
      ) : (
        <IconButton
          variant="secondary"
          label={t("controls.mute")}
          pressed
          aria-disabled="true"
          aria-description={lockHint}
          title={lockHint}
          icon={<MicOffIcon size={18} />}
          className="voice-room-join-toggle"
        />
      )}
      {modDeafened ? (
        <IconButton
          variant="secondary"
          label={t("controls.deafen")}
          pressed
          aria-disabled="true"
          aria-description={t("moderation.deafened")}
          title={t("moderation.deafened")}
          icon={<HeadsetOffIcon size={18} />}
          className="voice-room-join-toggle"
        />
      ) : (
        <IconButton
          variant="secondary"
          label={t("controls.deafen")}
          pressed={deafened}
          title={t(deafened ? "controls.undeafen" : "controls.deafen")}
          icon={
            deafened ? <HeadsetOffIcon size={18} /> : <HeadsetIcon size={18} />
          }
          onClick={() => toggleDeafen()}
          className="voice-room-join-toggle"
        />
      )}
    </>
  );
}

function useBoxSize<T extends HTMLElement>(
  active: boolean,
): [RefObject<T | null>, { width: number; height: number } | null] {
  const ref = useRef<T>(null);
  const [size, setSize] = useState<{ width: number; height: number } | null>(
    null,
  );
  useLayoutEffect(() => {
    const element = ref.current;
    if (!active || !element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() =>
      setSize((current) => {
        // Client sizes are CSS pixels, whatever the Textgröße zooms.
        const width = element.clientWidth;
        const height = element.clientHeight;
        // Hidden (the header in Kino) it measures nothing: it keeps the
        // size it will have again, so what it holds does not change.
        if (width === 0 && height === 0) return current;
        return current?.width === width && current.height === height
          ? current
          : { width, height };
      }),
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, [active]);
  return [ref, active ? size : null];
}
