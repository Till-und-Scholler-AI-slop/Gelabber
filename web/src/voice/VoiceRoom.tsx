// A voice channel's page: its header, the stage, and before joining the bar
// that joins. Join is a local state flip, ICE runs afterwards; camera and
// screen show their local streams at once.
//
// Everyone in the channel has one place on the stage: a circle, or their
// camera. Without a Live the places share the stage. Someone else's Live, a
// picture the user pinned (a press on it) or the server's whiteboard takes
// the front, other Lives stand beside it and the places in a row under it
// (stageLayout.ts). The own Live is a small preview unless pinned. Full
// screen (F) is the same stage on the whole screen. Without pictures the
// people may also sit around a table (Raum, RoomView). Outside the call the
// stage shows who is there and who is live; a Live is watched inside.
//
// GEL-180: each person shapes the stage for themselves. Whose camera is
// hidden here, the own included, is a circle that says so; the people
// without a picture can be left out, which a line under the stage says.
//
// GEL-322: the call of a direct message or a group is drawn here too, from
// `conversationPlace`. It has no room view, status, invite or ring of its
// own; under the people it says how those it calls answer.

import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { auth as authCatalog } from "../i18n/catalogs/auth.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { nameStyle, PLAIN_NAME } from "../people/nameStyle.ts";
import { memberPicture } from "../people/displayName.ts";
import { can } from "../servers/permissions.ts";
import { mayModerate } from "../servers/roles.ts";
import { usePreview } from "../servers/preview.ts";
import { holdSentence, useActiveHold } from "../servers/timeout.ts";
import type { ServerDetail } from "../servers/types.ts";
import { Avatar } from "../components/Avatar.tsx";
import { InviteDialog } from "../components/InviteDialog.tsx";
import { MemberProfileDialog } from "../components/MemberProfileDialog.tsx";
import { UserProfileDialog } from "../components/UserProfileDialog.tsx";
import { isDmTopic } from "../messages/notify.ts";
import { EyeIcon, PlusIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { setMemberPanelVideo } from "../components/memberPanelState.ts";
import { useSession } from "../auth/session.ts";
import { WhiteboardPart } from "../whiteboard/whiteboardPart.ts";
import {
  toggleMute,
  toggleShare,
  toggleSourceWatch,
  useVoice,
} from "./session.ts";
import {
  EMPTY_LIVE_PEOPLE,
  EMPTY_OCCUPANCY,
  useVoiceRoster,
  type VoiceFlags,
} from "./roster.ts";
import { CalledPeople } from "./CalledPeople.tsx";
import { CallLine, CallStatusDialog } from "./CallStatus.tsx";
import { canJoinVoice, joinChannel } from "./joinChannel.ts";
import { useSpeakingUsers } from "./speaking.ts";
import { VoiceTile, WatchStrip } from "./VoiceTile.tsx";
import { LiveWatchCount } from "./LiveWatchers.tsx";
import { JoinBar } from "./JoinBar.tsx";
import { OnlinePeople } from "./OnlinePeople.tsx";
import { Participant, type PersonOnStage } from "./Participant.tsx";
import { RingDialog } from "./RingDialog.tsx";
import { useRinging } from "./ringing.ts";
import { RoomView } from "./RoomView.tsx";
import { takeSeat } from "./roomSeat.ts";
import { StageViewMenu } from "./StageViewMenu.tsx";
import {
  frontOf,
  fullscreenKey,
  fullscreenMutes,
  modalOpen,
  panFor,
  placeStyle,
  roomRects,
  roomSeats,
  stagePeople,
  typingIn,
  type Rect,
} from "./stage.ts";
import { circleIn, stageLayout, type PlaceKind } from "./stageLayout.ts";
import {
  choicesFor,
  chooseBoard,
  chooseEven,
  chooseRoom,
  pinPicture,
  useStageChoices,
} from "./stageView.ts";
import { useMediaSettings } from "./settings.ts";
import { pushToTalkBinding } from "./shortcuts.ts";
import { keptOut } from "./userLimit.ts";
import { showsMuted } from "./voiceStore.ts";
import { hiddenCameras, useUserVolumes } from "./userVolume.ts";
import { useBoxSize, useFullscreenWithin, useGlide } from "./useStage.ts";
import { useLivePreview } from "./useLivePreview.ts";
import { useWake } from "./useWake.ts";
import { placeVoices } from "./voicePlaces.ts";
import { joinToWatch } from "./watchLive.ts";
import "./stage.css";

type StageTile = {
  id: string;
  userId: string;
  stream: MediaStream | null;
  name: string;
  mirror?: boolean;
  speaking?: boolean;
};

/** What a person's place shows of their microphone and headset. */
type PersonFlags = Omit<VoiceFlags, "channelId">;

/** A picture narrower than this has room for its name alone. */
const SMALL_PICTURE = 260;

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
   * carries the call's duration and "Ansicht". `hint`, a line under it on
   * the server's Lives, shows only outside this call; `actions` sit at its
   * right end. */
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
  const [profile, setProfile] = useState<{
    serverId: string;
    memberId: string;
  } | null>(null);
  const [inviting, setInviting] = useState(false);
  const [settingStatus, setSettingStatus] = useState(false);
  const ringing = useRinging((state) => state.channelId === channelId);
  const setRinging = (on: boolean) =>
    useRinging.setState({ channelId: on ? channelId : null });
  const choices = useStageChoices((state) => choicesFor(state, roomKey));
  const { pinned, even } = choices;
  const members = new Map(
    server.members.map((member) => [member.user_id, member]),
  );
  const occupants = Object.entries(roster).filter(
    ([id, flags]) => flags.channelId === channelId && (id !== me || here),
  );

  occupants.sort(([a], [b]) => Number(b === me) - Number(a === me));

  // Local join is immediate, before the server roster echo arrives.
  if (here && me && !occupants.some(([id]) => id === me)) {
    occupants.unshift([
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
        userId: id,
        stream: stream ?? null,
        name: t("room.liveTile", { name }),
      });
    }
    if (cameraOn && !self && hiddenHere.has(id)) hiddenSenders.add(id);
    else if (cameraOn && !(self && hideOwnPicture)) {
      cameras.set(id, {
        id: `${id}-v`,
        userId: id,
        stream: self ? voice.localCamera : (voice.remote[id]?.v ?? null),
        name,
        mirror: self,
        speaking: speaks(id, flags),
      });
    }
  }
  // Whoever went live first stays first, and in front, when another goes
  // live.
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

  const flagsOf = new Map(occupants);
  const own = me ? members.get(me) : undefined;
  const ownPicture = own ? memberPicture(own) : (user?.avatar_url ?? null);
  const reconnecting = here && voice.connection === "reconnecting";
  const pictures = [...shares, ...cameras.values()];
  const staged = pictures.length > 0;
  useEffect(() => {
    setMemberPanelVideo(staged);
    return () => setMemberPanelVideo(false);
  }, [staged]);
  const front = frontOf(shares, [...cameras.values()], { pinned, even, me });
  /** The server's whiteboard is in front, and the picture beside it. */
  const board = here && !conversation && choices.board;
  const leader = board ? null : front;
  /** The own Live, small unless it is pinned or all are the same size. */
  const ownLive = even
    ? undefined
    : shares.find((tile) => tile.userId === me && tile !== leader);
  const side = even
    ? []
    : shares.filter((tile) => tile !== leader && tile !== ownLive);
  const people = stagePeople(
    occupants.filter(([id]) => cameras.get(id) !== leader || leader === null),
    ([id]) => cameras.has(id) || shares.some((tile) => tile.userId === id),
    staged && onlyWithPicture,
  );
  // Outside, someone's Live is a picture to come in to.
  const watchable = here
    ? undefined
    : occupants.map(([id]) => id).find((id) => livePeople[id]);
  const joinable = allowed && !here;
  const mayInvite = can(server, "create_invites");
  // "Leute holen" (GEL-202).
  const mayRing = here && !preview && !conversation;
  const alone = mayRing && occupants.length === 1 && !staged && !board;

  const [windowRef, size] = useBoxSize<HTMLDivElement>();
  const stageRef = useRef<HTMLUListElement>(null);
  // No pictures: the people may sit in the room (GEL-205), as long as it
  // has a seat for everyone and fits.
  const seats =
    here && !staged && !conversation && !board
      ? roomSeats(occupants.map(([id, { seat }]) => ({ id, seat })))
      : null;
  const fits =
    seats !== null &&
    size !== null &&
    roomRects(seats.length, size.width, size.height) !== null;
  const roomStage = choices.room && fits ? seats : null;

  const evenShares = even ? shares : [];
  const kinds: PlaceKind[] = [
    ...evenShares.map(() => "picture" as const),
    ...(joinable ? (["person"] as const) : []),
    ...people.shown.map(([id]) =>
      cameras.has(id) ? ("picture" as const) : ("person" as const),
    ),
  ];
  const layout =
    size &&
    stageLayout(
      {
        front: board
          ? "board"
          : leader || watchable !== undefined
            ? "picture"
            : null,
        side: side.length,
        preview: ownLive !== undefined,
        places: kinds,
        plus: mayRing,
      },
      size.width,
      size.height,
    );
  /** The own place, there or free, leads. */
  const first = evenShares.length + (joinable ? 1 : 0);
  const rects = new Map<string, Rect | null | undefined>();
  if (layout) {
    if (leader) rects.set(leader.id, layout.front);
    side.forEach((tile, index) => rects.set(tile.id, layout.side[index]));
    if (ownLive) rects.set(ownLive.id, layout.preview);
    evenShares.forEach((tile, index) =>
      rects.set(tile.id, layout.places[index]),
    );
    people.shown.forEach(([id], index) =>
      rects.set(id, layout.places[index + first]),
    );
  }
  const rectOf = (id: string) => {
    const camera = cameras.get(id);
    return camera && camera === leader ? layout?.front : rects.get(id);
  };
  useGlide(
    stageRef,
    [
      board,
      leader?.id,
      even,
      ...pictures.map((tile) => tile.id),
      ...people.shown.map(([id]) => id),
      here,
    ].join(" "),
  );

  const roomRef = useRef<HTMLElement>(null);
  const [awake, wake] = useWake(false);
  const fullscreen = useFullscreenWithin(roomRef);
  /** What asked for full screen, and has the focus again after it. */
  const opener = useRef<Element | null>(null);
  const enterFull = () => {
    wake();
    opener.current = document.activeElement;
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
    // What asked for it is out of sight: the stage has the keys.
    if (fullscreen) roomRef.current?.focus({ preventScroll: true });
    else if (opener.current instanceof HTMLElement)
      opener.current.focus({ preventScroll: true });
  }, [fullscreen]);
  // The call ended: nothing is left to fill the screen.
  useEffect(() => {
    if (fullscreen && !here) leaveFull();
  }, [fullscreen, here]);
  const onStageKey = useEffectEvent((event: KeyboardEvent) => {
    const settings = useMediaSettings.getState();
    if (
      !fullscreenKey(
        event,
        settings.voiceInput === "ptt"
          ? pushToTalkBinding(settings.shortcuts)
          : null,
      ) ||
      typingIn(event.target) ||
      modalOpen() ||
      // One picture has the screen: its own strip leaves it.
      (document.fullscreenElement && !fullscreen)
    )
      return;
    event.preventDefault();
    if (fullscreen) leaveFull();
    else enterFull();
  });
  const mayFull = here && mayFullscreen();
  useEffect(() => {
    if (!mayFull) return;
    const onKey = (event: KeyboardEvent) => onStageKey(event);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [mayFull]);

  /** Where the stage shows each person, for "Räumlicher Klang" (GEL-194):
   * their place or seat, else their Live; nobody off the stage. Null while
   * it is closed or not measured: everyone keeps their place. */
  const places = ((): Record<string, number> | null => {
    if (!here || !size) return null;
    const pans: Record<string, number> = {};
    const put = (id: string | null, rect: Rect | null | undefined) => {
      if (id && rect) pans[id] = panFor(rect, size.width);
    };
    if (roomStage) {
      const room = roomRects(roomStage.length, size.width, size.height);
      roomStage.forEach((id, seat) => put(id, room?.seats[seat]));
    } else {
      for (const tile of shares) put(tile.userId, rects.get(tile.id));
      for (const [id] of occupants) put(id, rectOf(id));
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

  const person = (id: string, flags: PersonFlags): PersonOnStage => {
    const member = members.get(id);
    const own = id === me && here;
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
      muted: own ? showsMuted(voice) : flags.muted,
      deafened: own ? voice.deafened : flags.deafened,
      modMuted: (own ? voice.modMuted : flags.modMuted) ?? false,
      modDeafened: (own ? voice.modDeafened : flags.modDeafened) ?? false,
      // GEL-145: whom the viewer may moderate, as for kick and ban.
      moderation:
        member && me && id !== me && mayModerate(server, me, member)
          ? { server, channelId }
          : undefined,
      speaking: speaks(id, flags),
      live: isLive(id),
      cameraAway: hiddenSenders.has(id)
        ? "hidden"
        : own && voice.camera && hideOwnPicture
          ? "own"
          : null,
      conversation,
      camera: cameras.get(id) ?? null,
      onProfile: openProfile,
    };
  };
  /** A press on a smaller picture brings it to the front; the one in front
   * lets go in its menu. */
  const pinProps = (tile: StageTile) => ({
    pinned: pinned === tile.id,
    toggle: () => pinPicture(roomKey, pinned === tile.id ? null : tile.id),
    select: tile === leader ? undefined : () => pinPicture(roomKey, tile.id),
  });
  const placeOf = (rect: Rect | null | undefined) => ({
    className: `voice-stage-item${rect && rect.width < SMALL_PICTURE ? " is-small" : ""}`,
    style: rect
      ? ({
          ...placeStyle(rect),
          "--circle": `${circleIn(rect)}px`,
        } as CSSProperties)
      : undefined,
  });

  const liveTile = (tile: StageTile) => {
    const own = tile.userId === me;
    const pin = pinProps(tile);
    const sound = own ? voice.sourceAudio.s : undefined;
    return (
      <li key={tile.id} {...placeOf(rects.get(tile.id))}>
        <VoiceTile
          stream={tile.stream}
          label={tile.name}
          own={own}
          picture={own ? undefined : { userId: tile.userId, kind: "s" }}
          screen
          liveCaption={{
            name: own ? null : nameOf(tile.userId),
            watchers: (
              <LiveWatchCount
                serverId={server.id}
                channelId={channelId}
                owner={tile.userId}
                members={server.members}
              />
            ),
          }}
          soundNotice={
            sound === "unavailable"
              ? t("room.soundNotShared")
              : sound === "ended"
                ? t("room.soundEnded")
                : undefined
          }
          sourceWatch={
            own || !voice.sourceWatchSupported
              ? undefined
              : {
                  watching: voice.sourceSubscriptions[tile.userId]?.s === true,
                  toggle: () => toggleSourceWatch(tile.userId),
                  owner: tile.userId,
                  ownerName: plainName(tile.userId),
                }
          }
          onEnd={own ? () => toggleShare() : undefined}
          spotlight={tile === leader}
          pinned={pin.pinned}
          onTogglePin={pin.toggle}
          onSelect={pin.select}
        />
      </li>
    );
  };
  const personTile = ([id, flags]: (typeof occupants)[number]) => {
    const camera = cameras.get(id);
    const pin = camera && pinProps(camera);
    return (
      <Participant
        key={id}
        {...person(id, flags)}
        {...placeOf(rectOf(id))}
        front={camera !== undefined && camera === leader}
        pinned={pin?.pinned}
        onPin={pin?.toggle}
        onSelect={pin?.select}
      />
    );
  };
  // One element per person and Live in a fixed order: a place on the stage
  // is a position, so a pin or a camera never rebuilds a video.
  const onStage = new Set(people.shown.map(([id]) => id));
  if (leader) onStage.add(leader.userId);

  const stage = roomStage ? (
    <RoomView
      seats={roomStage}
      size={size}
      me={me}
      person={(id, seat) => (
        <Participant
          key={id}
          {...person(id, flagsOf.get(id) ?? NO_FLAGS)}
          {...placeOf(seat.rect)}
          style={
            {
              ...placeStyle(seat.rect),
              "--circle": `${seat.avatar}px`,
            } as CSSProperties
          }
        />
      )}
      onTake={(seat) => takeSeat(server.id, channelId, seat)}
    />
  ) : (
    <ul
      ref={stageRef}
      className="voice-stage"
      aria-label={t(conversation ? "call.participants" : "room.stage")}
      data-measured={layout ? "" : undefined}
      style={layout ? { height: layout.height } : undefined}
    >
      {board ? (
        <li key="board" {...placeOf(layout?.front)}>
          <WhiteboardPart.Component
            server={server}
            onClose={() => chooseBoard(roomKey, false)}
          />
        </li>
      ) : null}
      {watchable !== undefined ? (
        <ComeWatch
          key="watch"
          {...placeOf(layout?.front)}
          server={server}
          channelId={channelId}
          userId={watchable}
          name={nameOf(watchable)}
          onJoin={
            allowed
              ? () =>
                  joinToWatch({
                    serverId: server.id,
                    channelId,
                    channelName,
                    people: Object.keys(livePeople),
                  })
              : null
          }
        />
      ) : null}
      {shares.map(liveTile)}
      {occupants.filter(([id]) => onStage.has(id)).map(personTile)}
      {joinable ? (
        // A way in for the pointer. The keyboard and screen readers keep the
        // one button in the bar; this would only repeat it.
        <li
          key="own"
          {...placeOf(layout?.places[evenShares.length])}
          className="voice-stage-item voice-person is-free"
          aria-hidden="true"
        >
          <button
            type="button"
            tabIndex={-1}
            className="voice-person-circle"
            onClick={onJoin}
          >
            <Avatar
              id={me ?? null}
              name={user?.name ?? ""}
              url={ownPicture}
              size="lg"
              decorative
            />
          </button>
          <span className="voice-person-name">{t("room.yourPlace")}</span>
        </li>
      ) : null}
      {mayRing ? (
        <li
          key="plus"
          {...placeOf(layout?.plus)}
          className="voice-stage-item voice-stage-plus"
          hidden={layout !== null && layout.plus === null}
        >
          <button
            type="button"
            aria-label={t("ring.open")}
            title={t("ring.open")}
            onClick={() => setRinging(true)}
          >
            <PlusIcon size={20} />
          </button>
        </li>
      ) : null}
    </ul>
  );

  const reason = preview
    ? // A role preview joins nothing (GEL-110); the microphone's lock beside
      // it still says whether the role would speak.
      `${tr("preview.voice")}${roleJoins ? "" : ` ${t("room.noPermission")}`}`
    : hold
      ? holdSentence(hold)
      : full && canJoinVoice(server)
        ? ta("error.channelFull")
        : t("room.noPermission");
  return (
    <>
      <header className="lr-channel-header">
        {title}
        {here ? (
          <CallLine
            server={server}
            channelId={channelId}
            onSetStatus={
              conversation ? undefined : () => setSettingStatus(true)
            }
          />
        ) : null}
        <span className="lr-channel-header-spacer" />
        {here ? (
          <StageViewMenu
            onFullscreen={mayFull ? enterFull : null}
            even={
              staged ? { on: even, set: (on) => chooseEven(roomKey, on) } : null
            }
            room={
              fits
                ? {
                    on: choices.room,
                    set: (on) => chooseRoom(roomKey, on),
                  }
                : null
            }
          />
        ) : null}
        {actions}
      </header>
      {here ? null : hint}
      <section
        ref={roomRef}
        className="voice-room"
        aria-label={channelName}
        data-joined={here || undefined}
        data-full={fullscreen || undefined}
        data-awake={(fullscreen && awake) || undefined}
        data-reconnecting={reconnecting || undefined}
        tabIndex={fullscreen ? -1 : undefined}
        onPointerMove={fullscreen ? wake : undefined}
        onPointerDown={fullscreen ? wake : undefined}
        onKeyDown={
          fullscreen
            ? (event) => {
                wake();
                if (fullscreenMutes(event.nativeEvent)) {
                  event.preventDefault();
                  toggleMute();
                }
              }
            : undefined
        }
        onFocus={fullscreen ? wake : undefined}
      >
        <div
          ref={windowRef}
          className="voice-stage-window"
          data-scrolls={
            (layout && size && layout.height > size.height) || undefined
          }
        >
          {stage}
        </div>
        {reconnecting ? (
          <p className="voice-stage-note" role="status">
            {t("call.connecting")}
          </p>
        ) : null}
        {people.hidden > 0 ? (
          <p className="voice-stage-left-out">
            {t("room.peopleHidden", { count: people.hidden })}
          </p>
        ) : null}
        {alone ? (
          <OnlinePeople
            server={server}
            channelId={channelId}
            onInvite={mayInvite ? () => setInviting(true) : undefined}
          />
        ) : null}
        {conversation && here && !fullscreen ? (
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
      </section>
      {here ? null : (
        <JoinBar
          server={server}
          channelId={channelId}
          onJoin={allowed ? onJoin : null}
          reason={reason}
          toggles={allowed || roleJoins}
        />
      )}
    </>
  );
}

const NO_FLAGS: PersonFlags = { muted: false, deafened: false };

/** Whose cameras are hidden here as one string, so that a volume's change
 * draws no room again. */
const hiddenKey = (users: Parameters<typeof hiddenCameras>[0]) =>
  hiddenCameras(users).join(" ");

/** Whether an element may have the whole screen: not on an iPhone, nor where
 * the page around this one keeps it. */
const mayFullscreen = () =>
  typeof document !== "undefined" && document.fullscreenEnabled === true;

/** Before joining, in place of a Live: who is live, the preview image if
 * they share one, and the way in that also watches. */
function ComeWatch({
  className,
  style,
  server,
  channelId,
  userId,
  name,
  onJoin,
}: {
  className: string;
  style?: CSSProperties;
  server: ServerDetail;
  channelId: string;
  userId: string;
  name: string;
  /** Null where the user may not join. */
  onJoin: (() => void) | null;
}) {
  const t = useT(texts);
  const picture = useLivePreview(server, { userId, channelId });
  const small = className.includes("is-small");
  return (
    <li className={`${className} voice-come-watch`} style={style}>
      {picture ? <img src={picture} alt="" /> : null}
      {onJoin ? (
        <Button
          variant="primary"
          size={small ? "sm" : undefined}
          icon={<EyeIcon size={small ? 16 : 18} />}
          onClick={onJoin}
        >
          {t(small ? "watch.watch" : "watch.joinAndWatch")}
        </Button>
      ) : null}
      <p className="voice-video-caption voice-live-caption">
        <span className="voice-live-caption-badge">{t("live.badge")}</span>
        <span className="voice-live-caption-name">{name}</span>
      </p>
    </li>
  );
}
