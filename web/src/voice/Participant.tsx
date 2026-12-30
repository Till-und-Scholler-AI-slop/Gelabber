// One person on the stage of a room, in one place: a circle with their name
// under it, or in its stead their camera. A closed microphone or headset is
// a mark at the circle's edge, who speaks has a green ring. "…", a long
// press or a right click opens their menu: how loud they are here, their
// profile, whether their camera shows here (GEL-180), and for a moderator
// who outranks them what a moderator does (GEL-145).

import {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type RefObject,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import type { Member } from "../servers/types.ts";
import type { NameStyle } from "../people/nameStyle.ts";
import { StyledName } from "../components/StyledName.tsx";
import { Avatar } from "../components/Avatar.tsx";
import { AvatarFrame } from "../components/AvatarFrame.tsx";
import {
  CameraIcon,
  CameraOffIcon,
  HeadsetOffIcon,
  MicOffIcon,
  MoreIcon,
  SpeakerOffIcon,
} from "../components/Icons.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { UserVolumeControl } from "../components/UserVolumeControl.tsx";
import { CallMenu, CallMenuItem } from "./callMenu.tsx";
import { PopoutItem } from "./PictureMenu.tsx";
import type { CallPicture } from "./popout.ts";
import { userVolumeOf, useUserVolumes } from "./userVolume.ts";
import {
  ParticipantModeration,
  type VoiceModeration,
} from "./ParticipantModeration.tsx";
import { createLongPress } from "./stage.ts";
import { VoiceTile } from "./VoiceTile.tsx";
import { useShownPerson } from "../people/shownPerson.ts";
import { usePersonEntries } from "../people/usePersonEntries.ts";
import { memberPicture } from "../people/displayName.ts";
import "./stage.css";

/** A camera as the room shows it. */
export type CameraTile = {
  id: string;
  stream: MediaStream | null;
  name: string;
  mirror?: boolean;
  speaking?: boolean;
};

export type PersonOnStage = {
  id: string;
  member: Member | undefined;
  /** How their name is drawn here (GEL-82). */
  nameStyle: NameStyle;
  self: boolean;
  fallbackName: string;
  fallbackAvatar: string | null;
  muted: boolean;
  deafened: boolean;
  /** Muted, deafened by a moderator for everyone (GEL-145). */
  modMuted: boolean;
  modDeafened: boolean;
  /** Set where the viewer may moderate them: their menu offers it. */
  moderation?: VoiceModeration;
  speaking: boolean;
  live: boolean;
  /** Their camera sends and does not show here: `hidden` for someone
   * else's, `own` for the viewer's. */
  cameraAway: "hidden" | "own" | null;
  /** In the call of a direct message or a group (GEL-322). */
  conversation?: boolean;
  camera: CameraTile | null;
  onProfile: (memberId: string) => void;
};

export function Participant({
  id,
  member,
  nameStyle,
  self,
  fallbackName,
  fallbackAvatar,
  muted,
  deafened,
  modMuted,
  modDeafened,
  moderation,
  speaking,
  live,
  cameraAway,
  conversation = false,
  camera,
  onProfile,
  front = false,
  pinned = false,
  onPin,
  onSelect,
  className = "",
  style,
}: PersonOnStage & {
  /** Their camera is the picture in front. */
  front?: boolean;
  pinned?: boolean;
  /** Brings their camera to the front, or lets it go again. */
  onPin?: () => void;
  /** A press on their camera, while it is not in front. */
  onSelect?: () => void;
  className?: string;
  style?: CSSProperties;
}) {
  const t = useT(voice);
  const [menu, setMenu] = useState(false);
  const menuAnchor = useRef<HTMLButtonElement>(null);
  const hasMenu = Boolean(member) && !self;
  const [press] = useState(() => createLongPress(() => setMenu(true)));
  // Someone who leaves mid-press opens nothing.
  useEffect(() => press.up, [press]);
  // The viewer's nickname for them, if any (GEL-313).
  const shown = useShownPerson();
  const name = member
    ? shown({ id, name: member.name }).name
    : self
      ? fallbackName
      : t("people.member");
  const status = modDeafened
    ? t("moderation.deafened")
    : deafened
      ? t("participant.deafened")
      : modMuted
        ? t("moderation.muted")
        : muted
          ? t("participant.muted")
          : speaking
            ? t("participant.speaking")
            : t(
                conversation
                  ? "participant.presentInCall"
                  : "participant.present",
              );
  const about = [
    status,
    live ? t("live.badge") : null,
    cameraAway === "hidden"
      ? t("room.cameraHidden")
      : cameraAway === "own"
        ? t("room.ownCameraOnHint")
        : camera
          ? t("room.cameraOn")
          : null,
  ].filter(Boolean);
  const profile = () => {
    if (press.consumeClick()) return;
    if (member) onProfile(id);
  };
  const marks = (
    <Marks
      userId={id}
      self={self}
      muted={muted}
      deafened={deafened}
      byModerator={modMuted || modDeafened}
      modDeafened={modDeafened}
      cameraAway={cameraAway}
    />
  );
  const more = hasMenu ? (
    <IconButton
      ref={menuAnchor}
      size={camera ? "sm" : "xs"}
      label={t("participant.optionsLabel", { name })}
      aria-haspopup="menu"
      aria-expanded={menu}
      icon={<MoreIcon size={16} />}
      onClick={() => setMenu((open) => !open)}
      className={camera ? "voice-video-action" : "voice-person-more"}
    />
  ) : null;
  return (
    <li
      className={`voice-person ${speaking ? "is-speaking" : ""} ${camera ? "has-video" : ""} ${className}`}
      style={style}
      onPointerDown={hasMenu ? (event) => press.down(event) : undefined}
      onPointerMove={hasMenu ? (event) => press.move(event) : undefined}
      onPointerUp={hasMenu ? press.up : undefined}
      onPointerCancel={hasMenu ? press.up : undefined}
      onTouchEnd={
        hasMenu
          ? (event) => {
              // The finger that opened the menu lifts over its backdrop: no
              // click may follow and close it again.
              if (press.consumeClick()) event.preventDefault();
            }
          : undefined
      }
      onContextMenu={(event) => {
        // A right click, or Android's long press.
        if (!hasMenu) return;
        event.preventDefault();
        setMenu(true);
      }}
    >
      {camera ? (
        <VoiceTile
          stream={camera.stream}
          label={camera.name}
          own={self}
          picture={self ? undefined : { userId: id, kind: "v" }}
          mirror={camera.mirror ?? false}
          speaking={camera.speaking ?? false}
          caption={false}
          spotlight={front}
          pinned={pinned}
          onTogglePin={onPin}
          onSelect={onSelect}
          menu={more}
        />
      ) : (
        <button
          type="button"
          className="voice-person-circle"
          aria-label={t("participant.profileLabel", { name })}
          disabled={!member}
          onClick={profile}
        >
          <AvatarFrame
            decoration={member?.avatar_decoration}
            accent={member?.accent_color}
            speaking={speaking}
          >
            <Avatar
              // Initials and colour stay the account's (GEL-313).
              id={id}
              name={member?.name ?? name}
              url={member ? memberPicture(member) : fallbackAvatar}
              size="lg"
            />
          </AvatarFrame>
          {marks}
        </button>
      )}
      <span className="voice-person-name">
        <button
          type="button"
          className="voice-person-profile"
          disabled={!member}
          onClick={profile}
        >
          <StyledName style={nameStyle}>{name}</StyledName>
          {self ? <span> {t("participant.self")}</span> : null}
        </button>
        {camera ? marks : null}
        <span className="sr-only">{about.join(" · ")}</span>
      </span>
      {camera ? null : more}
      {hasMenu ? (
        <PersonMenu
          open={menu}
          onClose={() => setMenu(false)}
          anchor={menuAnchor}
          userId={id}
          name={name}
          accountName={member?.name ?? name}
          sendsCamera={camera !== null || cameraAway === "hidden"}
          picture={camera?.stream ? { userId: id, kind: "v" } : undefined}
          pinned={pinned}
          onPin={camera ? onPin : undefined}
          onProfile={() => onProfile(id)}
          moderation={moderation}
          modMuted={modMuted}
          modDeafened={modDeafened}
        />
      ) : null}
    </li>
  );
}

/** What is off about someone, at most as two small signs; the words are in
 * their status for a screen reader and in the tooltip. */
function Marks({
  userId,
  self,
  muted,
  deafened,
  byModerator,
  modDeafened,
  cameraAway,
}: {
  userId: string;
  self: boolean;
  muted: boolean;
  deafened: boolean;
  byModerator: boolean;
  modDeafened: boolean;
  cameraAway: PersonOnStage["cameraAway"];
}) {
  const t = useT(voice);
  const mutedHere = useUserVolumes(
    (s) => !self && userVolumeOf(userId, s.users).muted,
  );
  const closed = deafened || modDeafened;
  if (!muted && !closed && !byModerator && !mutedHere && !cameraAway)
    return null;
  return (
    <span className="voice-person-marks" aria-hidden="true">
      {cameraAway ? (
        <span
          title={t(
            cameraAway === "own" ? "room.ownCameraOnHint" : "room.cameraHidden",
          )}
        >
          {cameraAway === "own" ? (
            <CameraIcon size={14} />
          ) : (
            <CameraOffIcon size={14} />
          )}
        </span>
      ) : null}
      {mutedHere ? (
        <span title={t("userVolume.locallyMuted")}>
          <SpeakerOffIcon size={14} />
        </span>
      ) : null}
      {closed || muted || byModerator ? (
        <span
          className={byModerator ? "is-moderated" : undefined}
          title={t(
            modDeafened
              ? "moderation.deafened"
              : byModerator
                ? "moderation.muted"
                : closed
                  ? "participant.deafened"
                  : "participant.muted",
          )}
        >
          {closed ? <HeadsetOffIcon size={14} /> : <MicOffIcon size={14} />}
        </span>
      ) : null}
    </span>
  );
}

function PersonMenu({
  open,
  onClose,
  anchor,
  userId,
  name,
  accountName,
  sendsCamera,
  picture,
  pinned,
  onPin,
  onProfile,
  moderation,
  modMuted,
  modDeafened,
}: {
  open: boolean;
  onClose: () => void;
  anchor: RefObject<HTMLButtonElement | null>;
  userId: string;
  /** As the viewer sees it; `accountName` as mentions carry it. */
  name: string;
  accountName: string;
  sendsCamera: boolean;
  /** Their camera, where it can have a window of its own. */
  picture: CallPicture | undefined;
  pinned: boolean;
  onPin?: () => void;
  onProfile: () => void;
  moderation?: VoiceModeration;
  modMuted: boolean;
  modDeafened: boolean;
}) {
  const t = useT(voice);
  const [moderating, setModerating] = useState(false);
  // Each opening starts at the first level.
  const [wasOpen, setWasOpen] = useState(open);
  if (open !== wasOpen) {
    setWasOpen(open);
    if (open) setModerating(false);
  }
  return (
    <Popover
      open={open}
      onClose={onClose}
      anchor={anchor}
      label={name}
      role="menu"
      placement="bottom-end"
      className="voice-call-popover"
    >
      <CallMenu>
        {moderating && moderation ? (
          <ParticipantModeration
            moderation={moderation}
            userId={userId}
            modMuted={modMuted}
            modDeafened={modDeafened}
            onBack={() => setModerating(false)}
            onDone={onClose}
          />
        ) : (
          <>
            <UserVolumeControl userId={userId} name={name} />
            <hr className="shell-menu-separator" />
            <PersonEntries
              person={{ id: userId, name: accountName }}
              onProfile={onProfile}
              onDone={onClose}
            />
            {onPin ? (
              <CallMenuItem
                label={t(pinned ? "tile.unpin" : "tile.pin")}
                onSelect={() => {
                  onClose();
                  onPin();
                }}
              />
            ) : null}
            {picture ? <PopoutItem picture={picture} onDone={onClose} /> : null}
            {sendsCamera ? (
              <CameraShown userId={userId} onDone={onClose} />
            ) : null}
            {moderation ? (
              <CallMenuItem
                label={t("moderation.title")}
                onward
                onSelect={() => setModerating(true)}
              />
            ) : null}
          </>
        )}
      </CallMenu>
    </Popover>
  );
}

function CameraShown({
  userId,
  onDone,
}: {
  userId: string;
  onDone: () => void;
}) {
  const t = useT(voice);
  const hidden = useUserVolumes(
    (s) => userVolumeOf(userId, s.users).cameraHidden === true,
  );
  return (
    <CallMenuItem
      label={t(hidden ? "participant.showCamera" : "participant.hideCamera")}
      onSelect={() => {
        useUserVolumes.getState().setCameraHidden(userId, !hidden);
        onDone();
      }}
    />
  );
}

/** "Profil" and "Nachricht" of the person menu (GEL-313); the rest of it is
 * on their card. */
function PersonEntries({
  person,
  onProfile,
  onDone,
}: {
  person: { id: string; name: string };
  onProfile: () => void;
  onDone: () => void;
}) {
  const entries = usePersonEntries(person, {
    surface: "voice",
    openProfile: onProfile,
  });
  return entries.map((entry) =>
    entry.kind === "item" &&
    (entry.act === "profile" || entry.act === "message") ? (
      <CallMenuItem
        key={entry.act}
        label={entry.label}
        onSelect={() => {
          onDone();
          entry.onSelect();
        }}
      />
    ) : null,
  );
}
