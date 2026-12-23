// One person in a voice room: a card with their avatar, or their camera in
// its place; on the channel's stage a camera tile or a chip in the row of
// people without one, and in a call without pictures a tile of its own.
// "…", a long press or a right click opens their volume, whether their
// camera shows here (GEL-180) and their profile, and for a moderator who
// outranks them what a moderator does (GEL-145).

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
import { VoiceStateIcons } from "../components/VoiceStateIcons.tsx";
import { Avatar } from "../components/Avatar.tsx";
import { AvatarFrame } from "../components/AvatarFrame.tsx";
import { EyeIcon, LiveIcon, MoreIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { POPOVER_SHEET_QUERY } from "../components/ui/popoverPosition.ts";
import { useMediaQuery } from "../components/useMediaQuery.ts";
import {
  LocallyMutedIcon,
  UserVolumeControl,
} from "../components/UserVolumeControl.tsx";
import { userVolumeOf, useUserVolumes } from "./userVolume.ts";
import {
  ParticipantModeration,
  type VoiceModeration,
} from "./ParticipantModeration.tsx";
import { createLongPress } from "./stage.ts";
import { VoiceTile } from "./VoiceTile.tsx";
import { useShownPerson } from "../people/shownPerson.ts";
import {
  usePersonEntries,
  type MenuPerson,
} from "../people/usePersonEntries.ts";
import "./room.css";
import { memberPicture } from "../people/displayName.ts";

/** A camera as the room shows it. */
export type CameraTile = {
  id: string;
  stream: MediaStream | null;
  name: string;
  mirror?: boolean;
  speaking?: boolean;
};

/** One person in the room, once: their camera in place of the avatar while
 * it is on. "…", a long press or a right click opens their volume.
 *
 * As a `tile` on the channel's stage the camera fills the item, the name
 * and marks on it in one label; `className` and `style` place it there. */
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
  media,
  cameraHidden = false,
  conversation = false,
  camera,
  pinned,
  onTogglePin,
  channelName,
  onProfile,
  tile = false,
  spotlight = false,
  pinnable = true,
  onSelect,
  className,
  style,
  fill,
  strip,
}: {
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
  media: string | null;
  /** Their camera is on and hidden here: the avatar says so. */
  cameraHidden?: boolean;
  /** In the call of a direct message or a group (GEL-322). */
  conversation?: boolean;
  camera: CameraTile | null;
  pinned: string | null;
  onTogglePin: (id: string) => void;
  channelName: string;
  onProfile: (memberId: string) => void;
  tile?: boolean;
  /** The camera fills the stage in Fokus. */
  spotlight?: boolean;
  /** False where the camera is in front for good, as in Kino. */
  pinnable?: boolean;
  /** A press on the camera brings it to the front. */
  onSelect?: () => void;
  className?: string;
  style?: CSSProperties;
  /** A tile of the people stage, in a call without pictures: the avatar
   * this many pixels across, and `small` drops the status line. */
  fill?: { avatar: number; small: boolean };
  /** In Fokus's row: one status line under the name, that they are live,
   * else that they watch the Live in front, else their state. */
  strip?: { live: boolean; watching: boolean };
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
  const stripState = strip?.live ? "live" : strip?.watching ? "watching" : null;
  const about = [
    status,
    media,
    cameraHidden ? t("room.cameraHidden") : null,
  ].filter(Boolean);
  const profile = () => {
    if (press.consumeClick()) return;
    if (member) onProfile(id);
  };
  const marks = (
    <span className="voice-room-participant-marks">
      {self ? null : <VolumeChip userId={id} />}
      {self ? null : <LocallyMutedIcon userId={id} />}
      <VoiceStateIcons
        inVoice
        muted={muted}
        deafened={deafened}
        modMuted={modMuted}
        modDeafened={modDeafened}
        channelName={channelName}
      />
    </span>
  );
  return (
    <li
      className={[
        "voice-room-participant",
        speaking ? "is-speaking" : "",
        camera ? "has-video" : "",
        cameraHidden ? "has-hidden-camera" : "",
        fill ? "is-fill" : "",
        fill?.small ? "is-small" : "",
        className,
      ]
        .filter(Boolean)
        .join(" ")}
      style={
        fill
          ? ({
              ...style,
              "--person-avatar": `${fill.avatar}px`,
            } as CSSProperties)
          : style
      }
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
        // A right click, or Android's long press: the volume menu.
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
          spotlight={spotlight}
          pinned={pinned === camera.id}
          onTogglePin={pinnable ? () => onTogglePin(camera.id) : undefined}
          onSelect={onSelect}
        />
      ) : (
        <button
          type="button"
          className="voice-room-avatar"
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
              className={speaking ? "is-speaking" : ""}
            />
          </AvatarFrame>
          <span className="voice-room-connection" aria-hidden="true" />
        </button>
      )}
      <span className="voice-room-participant-text">
        {tile ? marks : null}
        <strong>
          <button
            type="button"
            className="voice-room-profile-name"
            disabled={!member}
            onClick={profile}
          >
            <StyledName style={nameStyle}>{name}</StyledName>
            {self ? (
              <span className="voice-room-self"> {t("participant.self")}</span>
            ) : null}
          </button>
        </strong>
        {/* The state, then a camera or a Live. A tile and a chip say it to
            a screen reader only; Fokus's row shows its one line. */}
        {strip ? (
          <span
            className={`voice-room-participant-status${stripState ? ` is-${stripState}` : ""}`}
          >
            {stripState === "live" ? <LiveIcon size={12} /> : null}
            {stripState === "watching" ? <EyeIcon size={12} /> : null}
            {stripState === "live"
              ? self
                ? t("live.youAreLive")
                : t("strip.isLive")
              : stripState === "watching"
                ? t("strip.watching")
                : cameraHidden
                  ? t("room.cameraHidden")
                  : status}
          </span>
        ) : (
          <span className="voice-room-participant-status">
            {about.join(" · ")}
          </span>
        )}
      </span>
      {tile ? null : marks}
      {hasMenu ? (
        <>
          <IconButton
            ref={menuAnchor}
            size="xs"
            label={t("participant.optionsLabel", { name })}
            aria-haspopup="dialog"
            aria-expanded={menu}
            icon={<MoreIcon size={16} />}
            onClick={() => setMenu((open) => !open)}
            className="voice-room-participant-more"
          />
          <ParticipantMenu
            open={menu}
            onClose={() => setMenu(false)}
            anchor={menuAnchor}
            userId={id}
            name={name}
            accountName={member?.name ?? name}
            onProfile={() => {
              setMenu(false);
              onProfile(id);
            }}
            moderation={moderation}
            modMuted={modMuted}
            modDeafened={modDeafened}
          />
        </>
      ) : null}
    </li>
  );
}

function ParticipantMenu({
  open,
  onClose,
  anchor,
  userId,
  name,
  accountName,
  onProfile,
  moderation,
  modMuted,
  modDeafened,
}: {
  open: boolean;
  onClose: () => void;
  anchor: RefObject<HTMLButtonElement | null>;
  userId: string;
  /** As the viewer sees it; `accountName` as mentions and reports carry
   * it. */
  name: string;
  accountName: string;
  onProfile: () => void;
  moderation?: VoiceModeration;
  modMuted: boolean;
  modDeafened: boolean;
}) {
  const t = useT(voice);
  const cameraHidden = useUserVolumes(
    (s) => userVolumeOf(userId, s.users).cameraHidden === true,
  );
  // A bottom sheet shows the name as its title already.
  const sheet = useMediaQuery(POPOVER_SHEET_QUERY);
  return (
    <Popover
      open={open}
      onClose={onClose}
      anchor={anchor}
      label={name}
      placement="bottom-end"
      className="voice-participant-menu"
    >
      {sheet ? null : (
        <strong className="voice-participant-name">{name}</strong>
      )}
      <UserVolumeControl userId={userId} name={name} />
      <Button
        size="sm"
        variant="ghost"
        className="voice-participant-profile"
        onClick={() => {
          useUserVolumes.getState().setCameraHidden(userId, !cameraHidden);
          onClose();
        }}
      >
        {t(cameraHidden ? "participant.showCamera" : "participant.hideCamera")}
      </Button>
      {moderation ? (
        <ParticipantModeration
          moderation={moderation}
          userId={userId}
          modMuted={modMuted}
          modDeafened={modDeafened}
          onDone={onClose}
        />
      ) : null}
      {open ? (
        <PersonEntries
          person={{ id: userId, name: accountName }}
          onProfile={onProfile}
          onDone={onClose}
        />
      ) : null}
    </Popover>
  );
}

/** Below the voice entries, the person menu's (GEL-313), "Profil" first. */
function PersonEntries({
  person,
  onProfile,
  onDone,
}: {
  person: MenuPerson;
  onProfile: () => void;
  onDone: () => void;
}) {
  const entries = usePersonEntries(person, {
    surface: "voice",
    openProfile: onProfile,
  });
  return (
    <>
      <hr className="shell-menu-separator" />
      {entries.map((entry, index) =>
        entry.kind === "item" ? (
          <Button
            key={`${index}-${entry.label}`}
            size="sm"
            variant="ghost"
            className={`voice-participant-profile${entry.danger ? " is-danger" : ""}`}
            onClick={() => {
              onDone();
              entry.onSelect();
            }}
          >
            {entry.label}
          </Button>
        ) : entry.kind === "separator" ? (
          <hr key={`separator-${index}`} className="shell-menu-separator" />
        ) : null,
      )}
    </>
  );
}

/** A volume other than 100 % stays in sight on the card. */
function VolumeChip({ userId }: { userId: string }) {
  const t = useT(voice);
  const level = useUserVolumes((s) => userVolumeOf(userId, s.users));
  if (level.muted || level.volume === 1) return null;
  return (
    <span
      className="voice-room-volume-chip"
      title={t("participant.localVolume")}
    >
      <span className="sr-only">{t("userVolume.volume")} </span>
      {t("percent", { percent: Math.round(level.volume * 100) })}
    </span>
  );
}
