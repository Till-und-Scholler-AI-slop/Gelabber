// The menu of a picture on the stage, behind its "…" and a right click. For
// someone else's Live: its volume (GEL-215), what gives way on a weak
// download (GEL-32), which holds for this call, a window of its own
// (GEL-238) and the end of watching. For every picture: in front or not.

import { useEffect, useRef } from "react";

import { GearIcon, MoreIcon } from "../components/Icons.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { notifyError } from "../components/toasts.ts";
import { VolumeLine } from "../components/VolumeLine.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { CallMenu, CallMenuItem } from "./callMenu.tsx";
import { liveVolumeOf, MAX_LIVE_VOLUME, useLiveVolumes } from "./liveVolume.ts";
import {
  canPopOut,
  popIn,
  popOut,
  preparePopout,
  usePoppedOut,
  type CallPicture,
} from "./popout.ts";
import { setLiveViewMode, useVoice, type LiveViewMode } from "./session.ts";
import { useMediaSettings } from "./settings.ts";

const ON_BAD_CONNECTION = [
  { mode: null, label: "view.auto" },
  { mode: "sharp", label: "view.sharp" },
  { mode: "smooth", label: "view.smooth" },
] as const satisfies readonly { mode: LiveViewMode | null; label: string }[];

export function PictureMenu({
  open,
  onOpen,
  liveOwner,
  picture,
  name,
  pinned = false,
  onPin,
  onStopWatching,
  strip = false,
}: {
  open: boolean;
  onOpen: (open: boolean) => void;
  /** Whose watched Live it is; without one, a camera or the own Live. */
  liveOwner: string | undefined;
  /** The picture, if it is someone else's and plays here. */
  picture: CallPicture | undefined;
  name: string;
  pinned?: boolean;
  onPin?: () => void;
  onStopWatching?: () => void;
  /** In the strip of the full screen, which has its volume and the end of
   * watching beside it. */
  strip?: boolean;
}) {
  const t = useT(voice);
  const anchor = useRef<HTMLButtonElement>(null);
  const close = () => onOpen(false);
  const movable = picture !== undefined && canPopOut();
  if (!liveOwner && !movable && !onPin) return null;
  const label = t("view.optionsLabel", { name });
  return (
    <>
      {strip ? (
        <button
          ref={anchor}
          type="button"
          aria-label={label}
          aria-haspopup="menu"
          aria-expanded={open}
          className="voice-watch-button"
          onClick={() => onOpen(!open)}
        >
          <GearIcon size={16} />
        </button>
      ) : (
        <IconButton
          ref={anchor}
          size="sm"
          label={label}
          title={t("view.options")}
          aria-haspopup="menu"
          aria-expanded={open}
          icon={<MoreIcon size={16} />}
          onClick={() => onOpen(!open)}
          className="voice-video-action"
        />
      )}
      <Popover
        open={open}
        onClose={close}
        anchor={anchor}
        label={label}
        role="menu"
        placement={strip ? "top-end" : "bottom-end"}
        className="voice-call-popover"
      >
        <CallMenu>
          {liveOwner ? (
            <>
              {strip ? null : (
                <>
                  <LiveVolumeLine owner={liveOwner} />
                  <hr className="shell-menu-separator" />
                </>
              )}
              <OnBadConnection userId={liveOwner} onDone={close} />
              {movable || onPin || onStopWatching ? (
                <hr className="shell-menu-separator" />
              ) : null}
            </>
          ) : null}
          {onPin ? (
            <CallMenuItem
              label={t(pinned ? "tile.unpin" : "tile.pin")}
              onSelect={() => {
                close();
                onPin();
              }}
            />
          ) : null}
          {movable ? <PopoutItem picture={picture} onDone={close} /> : null}
          {onStopWatching ? (
            <CallMenuItem
              label={t("tile.stopWatching")}
              onSelect={() => {
                close();
                onStopWatching();
              }}
            />
          ) : null}
        </CallMenu>
      </Popover>
    </>
  );
}

function LiveVolumeLine({ owner }: { owner: string }) {
  const t = useT(voice);
  const live = useLiveVolumes((s) => liveVolumeOf(owner, s.lives));
  const allMuted = useMediaSettings((s) => s.sourceAudioMuted);
  const deafened = useVoice((s) => s.deafened);
  const { setVolume, setMuted } = useLiveVolumes.getState();
  return (
    <VolumeLine
      label={t("liveSound.volumeOne")}
      volume={live.volume}
      max={MAX_LIVE_VOLUME}
      muted={live.muted || allMuted}
      disabled={deafened}
      onVolume={(volume) => setVolume(owner, volume)}
      mute={{
        label: t("liveSound.off"),
        onChange: (muted) => {
          // The sound of all Lives is off: this one's button brings it back.
          if (allMuted)
            useMediaSettings.getState().patch({ sourceAudioMuted: false });
          setMuted(owner, muted);
        },
      }}
    />
  );
}

/** "Eigenes Fenster", or back out of it. */
export function PopoutItem({
  picture: { userId, kind },
  onDone,
}: {
  picture: CallPicture;
  onDone: () => void;
}) {
  const t = useT(voice);
  const out = usePoppedOut({ userId, kind });
  const offered = canPopOut();
  useEffect(
    () => (out || !offered ? undefined : preparePopout({ userId, kind })),
    [userId, kind, out, offered],
  );
  if (!offered) return null;
  return (
    <CallMenuItem
      label={t(out ? "tile.popIn" : "tile.popOut")}
      onSelect={() => {
        if (out) popIn();
        else
          popOut({ userId, kind }).catch(() =>
            notifyError(new Error(t("tile.popOutFailed"))),
          );
        onDone();
      }}
    />
  );
}

function OnBadConnection({
  userId,
  onDone,
}: {
  userId: string;
  onDone: () => void;
}) {
  const t = useT(voice);
  const current = useVoice((s) => s.liveViewModes[userId] ?? null);
  return (
    <div role="group" aria-label={t("view.quality")}>
      <h3 className="ui-section">{t("view.quality")}</h3>
      {ON_BAD_CONNECTION.map(({ mode, label }) => (
        <CallMenuItem
          key={label}
          label={t(label)}
          checked={current === mode}
          onSelect={() => {
            onDone();
            setLiveViewMode(userId, mode);
          }}
        />
      ))}
    </div>
  );
}
