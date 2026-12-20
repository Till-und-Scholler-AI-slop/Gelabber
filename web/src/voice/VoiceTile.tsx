// Local or remote video tile. srcObject is set in an effect so the
// preview can appear in the same frame as the stream, without SDP.
//
// Two actions per tile: "Anheften" pins it to the front of the stage,
// "Vollbild" gives it the screen (the element where the page may go
// fullscreen, the video's own player on an iPhone, the large view
// otherwise). Fullscreen and the large view hide the call bar, so they
// bring a strip of their own: mute, deafen, stream sound, stop watching
// and the way out. It hides after a few idle seconds.
//
// Someone else's Live can be zoomed while it is in front, in fullscreen or
// in the large view (GEL-218): Ctrl and the wheel, two fingers, or + and −
// on the focused picture (useLiveZoom.ts).

import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type Dispatch,
  type KeyboardEvent,
  type ReactNode,
  type SetStateAction,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import {
  CollapseIcon,
  ExpandIcon,
  EyeOffIcon,
  PinIcon,
  SpeakerIcon,
  SpeakerOffIcon,
} from "../components/Icons.tsx";
import { VoiceAudioToggles } from "../components/VoiceControls.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { toggleMute, useVoice } from "./session.ts";
import {
  PLAYBACK_SLIDER_MAX,
  playbackSliderFill,
  playbackSliderPosition,
  playbackSliderVolume,
  useMediaSettings,
} from "./settings.ts";
import {
  FRAME_LOADING_MS,
  FRAME_STALLED_MS,
  fullscreenMutes,
  fullscreenRoute,
} from "./stage.ts";
import { LiveViewMenu } from "./LiveViewMenu.tsx";
import { useLiveZoom } from "./useLiveZoom.ts";
import { useWake } from "./useWake.ts";
import { usePictureWakeLock } from "./wakeLock.ts";
import { WHOLE, zoomPercent, type Zoom } from "./zoom.ts";
import "./viewer.css";

type VoiceTileProps = {
  stream: MediaStream | null;
  label: string;
  /** The viewer's own camera or Live: a preview, which does not keep the
   * screen on as a received picture does (GEL-152). */
  own?: boolean;
  mirror?: boolean;
  screen?: boolean;
  /** The camera's owner is speaking. */
  speaking?: boolean;
  /** In front on the stage (Fokus, Kino). */
  spotlight?: boolean;
  /** "Anheften": whether the picture is pinned to the front. */
  pinned?: boolean;
  onTogglePin?: () => void;
  /** A press on the picture: Fokus's row brings it to the front. */
  onSelect?: () => void;
  /** False where a press on the picture leaves it (the floating view goes
   * back to the call): no "Vollbild", and no double click that would start
   * in a view that is gone. */
  fullscreen?: boolean;
  /** False where the name is written next to the tile already. */
  caption?: boolean;
  /** Someone else's Live in the call: whether it plays here, and its
   * owner, whose picture quality this viewer can choose (GEL-32). */
  sourceWatch?: { watching: boolean; toggle: () => void; owner?: string };
  /** The own Live's sound, in words: a tag beside the Live tag, the full
   * sentence for screen readers and on hover. */
  sourceAudioNotice?: string;
  /** Whether that sound goes out. */
  sourceAudioOn?: boolean;
  /** Watching this Live without being in the call: how to stop. */
  onStopWatching?: () => void;
  /** A Live on the channel's stage: its caption is the LIVE badge, the
   * owner's name and `watchers`, the count of who watches. */
  liveCaption?: { name: string; watchers: ReactNode };
};

export function VoiceTile(props: VoiceTileProps) {
  const [viewing, setViewing] = useState(false);
  const [filling, setFilling] = useState(false);
  // One zoom for the tile and its large view: opening or leaving either
  // keeps it.
  const [value, setValue] = useState(WHOLE);
  const on = Boolean(
    props.screen &&
    !props.own &&
    (props.sourceWatch?.watching ?? true) &&
    (props.spotlight || viewing || filling),
  );
  // Another picture came to the front, or this Live is watched no more.
  if (!on && value !== WHOLE) setValue(WHOLE);
  const zoom: TileZoom = { on, value, set: setValue };
  return (
    <>
      <VideoSurface
        {...props}
        zoom={zoom}
        filling={filling}
        onFilling={setFilling}
        onViewer={() => setViewing(true)}
      />
      {viewing && (
        <StreamViewer
          {...props}
          zoom={zoom}
          onClose={() => setViewing(false)}
        />
      )}
    </>
  );
}

type TileZoom = {
  on: boolean;
  value: Zoom;
  set: Dispatch<SetStateAction<Zoom>>;
};
const NO_ZOOM: TileZoom = { on: false, value: WHOLE, set: () => {} };

/** The large view: fullscreen where the page cannot have it. */
export function StreamViewer(
  props: VoiceTileProps & { zoom?: TileZoom; onClose: () => void },
) {
  const t = useT(voice);
  const dialogRef = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = dialogRef.current;
    const opener =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    dialog?.showModal();
    return () => {
      dialog?.close();
      if (opener?.isConnected) opener.focus({ preventScroll: true });
    };
  }, []);
  return (
    <dialog
      ref={dialogRef}
      className="stream-viewer"
      aria-label={t("tile.fullscreenLabel", { name: props.label })}
      onCancel={(event) => {
        event.preventDefault();
        props.onClose();
      }}
    >
      <VideoSurface
        {...props}
        viewer
        onExit={props.onClose}
        onTogglePin={undefined}
        onSelect={undefined}
        fullscreen
      />
    </dialog>
  );
}

/** How long `key` has waited for its first picture. */
function useFrameWait(
  key: string,
  waiting: boolean,
): "idle" | "loading" | "stalled" {
  const [phase, setPhase] = useState<{
    key: string;
    phase: "loading" | "stalled";
  } | null>(null);
  useEffect(() => {
    if (!waiting) return;
    const loading = setTimeout(
      () => setPhase({ key, phase: "loading" }),
      FRAME_LOADING_MS,
    );
    const stalled = setTimeout(
      () => setPhase({ key, phase: "stalled" }),
      FRAME_STALLED_MS,
    );
    return () => {
      clearTimeout(loading);
      clearTimeout(stalled);
    };
  }, [key, waiting]);
  return waiting && phase?.key === key ? phase.phase : "idle";
}

/** Screens and Live fill a phone held sideways. Desktop browsers refuse the
 * lock, which is fine. */
function lockLandscape(lock: boolean): void {
  const orientation = screen.orientation as
    (ScreenOrientation & { lock?: (to: string) => Promise<void> }) | undefined;
  try {
    if (lock) void orientation?.lock?.("landscape").catch(() => {});
    else orientation?.unlock?.();
  } catch {
    // No orientation API here.
  }
}

function VideoSurface({
  stream,
  label,
  own = false,
  mirror,
  screen: isScreen,
  speaking,
  spotlight,
  pinned = false,
  onTogglePin,
  onSelect,
  fullscreen: offersFullscreen = true,
  caption = true,
  sourceWatch,
  sourceAudioNotice,
  sourceAudioOn = false,
  onStopWatching,
  liveCaption,
  zoom = NO_ZOOM,
  filling = false,
  onFilling,
  onViewer,
  onExit,
  viewer = false,
}: VoiceTileProps & {
  zoom?: TileZoom;
  /** This tile is the page's fullscreen element. */
  filling?: boolean;
  onFilling?: (filling: boolean) => void;
  onViewer?: () => void;
  onExit?: () => void;
  viewer?: boolean;
}) {
  const t = useT(voice);
  const [framed, setFramed] = useState<MediaStream | null>(null);
  const picture = stream !== null && framed === stream;
  const playing = usePictureWakeLock(stream, !own);
  const joined = useVoice((s) => s.status === "joined");
  const figureRef = useRef<HTMLElement>(null);
  const [awake, wake] = useWake(viewer);
  const immersive = viewer || filling;
  const wasFullscreen = useRef(false);
  const refocus = useRef(false);
  useEffect(() => {
    const update = () => {
      const figure = figureRef.current;
      const on = document.fullscreenElement === figure;
      const was = wasFullscreen.current;
      wasFullscreen.current = on;
      onFilling?.(on);
      if (on) wake();
      else if (was) {
        if (isScreen) lockLandscape(false);
        const active = document.activeElement;
        refocus.current =
          active === null ||
          active === document.body ||
          Boolean(figure?.contains(active));
      }
    };
    document.addEventListener("fullscreenchange", update);
    return () => document.removeEventListener("fullscreenchange", update);
  }, [isScreen, wake, onFilling]);
  useEffect(() => {
    const figure = figureRef.current;
    // The button that asked for fullscreen makes way for the strip: the
    // picture takes the focus, and with it M and Space. Back out, the
    // button has it again.
    if (filling) figure?.focus({ preventScroll: true });
    else if (refocus.current)
      figure
        ?.querySelector<HTMLElement>("[data-fullscreen-toggle]")
        ?.focus({ preventScroll: true });
    refocus.current = false;
  }, [filling]);
  const ref = useRef<HTMLVideoElement>(null);
  const zoomable = zoom.on && (spotlight || immersive);
  const zooming = useLiveZoom({
    on: zoomable,
    oneFinger: immersive,
    zoom: zoom.value,
    setZoom: zoom.set,
    figureRef,
    videoRef: ref,
  });
  const enterFullscreen = async () => {
    const figure = figureRef.current;
    const route = fullscreenRoute(
      document.fullscreenEnabled,
      ref.current as { webkitEnterFullscreen?: unknown } | null,
    );
    if (route === "element" && figure?.requestFullscreen) {
      try {
        await figure.requestFullscreen();
        if (isScreen) lockLandscape(true);
        return;
      } catch {
        // Refused (an embedding frame, a policy): the large view instead.
      }
    } else if (route === "video" && ref.current) {
      (
        ref.current as { webkitEnterFullscreen?: () => void }
      ).webkitEnterFullscreen?.();
      return;
    }
    onViewer?.();
  };
  const exitFullscreen = () => {
    if (document.fullscreenElement === figureRef.current)
      void document.exitFullscreen().catch(() => {});
    else onExit?.();
  };
  const [blockedStream, setBlockedStream] = useState<MediaStream | null>(null);
  const play = useCallback(() => {
    const el = ref.current;
    if (!el || !stream) return;
    const failed = (error: unknown) => {
      if (
        el.srcObject !== stream ||
        (error as { name?: string })?.name === "AbortError"
      )
        return;
      setBlockedStream(stream);
    };
    try {
      void el
        .play()
        ?.then(() => {
          if (el.srcObject === stream) setBlockedStream(null);
        })
        .catch(failed);
    } catch (error) {
      failed(error);
    }
  }, [stream]);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.srcObject = stream;
    if (stream) {
      play();
      const onUnmute = () => play();
      stream.getVideoTracks().forEach((track) => {
        track.addEventListener("unmute", onUnmute);
      });
      return () => {
        stream.getVideoTracks().forEach((track) => {
          track.removeEventListener("unmute", onUnmute);
        });
        el.srcObject = null;
      };
    }
    return () => {
      el.srcObject = null;
    };
  }, [stream, play]);

  const blocked = stream !== null && blockedStream === stream;
  // A picture is due unless the source is not watched.
  const due = !picture && !blocked && !(sourceWatch && !sourceWatch.watching);
  const [reloads, setReloads] = useState(0);
  const wait = useFrameWait(`${stream?.id ?? "none"}:${reloads}`, due);
  const canReload = Boolean(sourceWatch?.watching || stream);
  const reload = () => {
    if (sourceWatch?.watching) {
      // Off and on again: the server sends the source afresh.
      sourceWatch.toggle();
      sourceWatch.toggle();
    } else {
      const el = ref.current;
      if (el && stream) {
        el.srcObject = null;
        el.srcObject = stream;
        play();
      }
    }
    setReloads((count) => count + 1);
  };
  const stopWatching = sourceWatch?.watching
    ? sourceWatch.toggle
    : onStopWatching;
  // Stream sound plays for someone else's screen or Live.
  const streamSound = Boolean(isScreen && (sourceWatch || onStopWatching));
  const fit = isScreen || spotlight || immersive;
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const zoomed = zooming.onKeyDown(event);
    if (!immersive) return;
    wake();
    if (zoomed) return;
    if (joined && fullscreenMutes(event.nativeEvent)) {
      event.preventDefault();
      toggleMute();
    }
  };
  // Under a finger the actions show on a first tap; that tap does not also
  // press one of them unseen.
  const shownOnPress = useRef(true);

  return (
    <figure
      ref={figureRef}
      aria-label={caption && !zoomable ? undefined : label}
      aria-keyshortcuts={zoomable ? "Plus - 0" : undefined}
      tabIndex={zoomable ? 0 : immersive ? -1 : undefined}
      data-awake={awake || undefined}
      data-zoomable={zoomable || undefined}
      data-zoomed={zooming.zoomed || undefined}
      onPointerMove={(event) => {
        if (immersive) wake();
        zooming.onPointerMove(event);
      }}
      onPointerUp={zooming.onPointerEnd}
      onPointerCancel={zooming.onPointerEnd}
      onPointerDown={(event) => {
        zooming.onPointerDown(event);
        if (immersive) wake();
        else if (event.pointerType !== "mouse") {
          shownOnPress.current = awake;
          wake();
        }
      }}
      onClickCapture={(event) => {
        const hidden = !shownOnPress.current;
        shownOnPress.current = true;
        if (
          zooming.endsDrag(event) ||
          (hidden && (event.target as Element).closest(".voice-video-actions"))
        ) {
          event.preventDefault();
          event.stopPropagation();
        }
      }}
      onFocus={immersive ? wake : undefined}
      onKeyDown={onKeyDown}
      onClick={
        onSelect
          ? (event) => {
              // The picture, not one of the buttons on it or a menu of it.
              const target = event.target as Element;
              if (
                event.currentTarget.contains(target) &&
                !target.closest("button, a, input")
              )
                onSelect();
            }
          : undefined
      }
      className={[
        "voice-video-tile",
        viewer ? "voice-video-viewer" : "",
        spotlight ? "is-spotlight" : "",
        onSelect ? "is-selectable" : "",
        speaking ? "is-speaking" : "",
      ]
        .filter(Boolean)
        .join(" ")}
    >
      <video
        ref={ref}
        autoPlay
        playsInline
        muted
        onLoadedData={() => setFramed(stream)}
        onPlaying={() => {
          setFramed(stream);
          playing.onPlaying();
        }}
        onPause={playing.onPause}
        onEmptied={playing.onEmptied}
        onEnded={playing.onEnded}
        onDoubleClick={
          offersFullscreen
            ? (event) => {
                if (zooming.endsDrag(event)) return;
                if (immersive) exitFullscreen();
                else void enterFullscreen();
              }
            : undefined
        }
        style={{ transform: zooming.transform }}
        className={[
          "size-full",
          fit ? "object-contain" : "object-cover",
          mirror ? "-scale-x-100" : "",
          stream ? "" : "opacity-0",
        ].join(" ")}
      />
      {blocked ? (
        <div className="voice-video-overlay">
          <p role="status">{t("tile.playbackBlocked")}</p>
          <Button size="sm" variant="primary" onClick={play}>
            {t("tile.startPlayback")}
          </Button>
        </div>
      ) : null}
      {sourceWatch && !sourceWatch.watching ? (
        <div className="voice-source-watch-overlay">
          <button type="button" onClick={sourceWatch.toggle}>
            {t("watch.watch")}
          </button>
        </div>
      ) : null}
      {/* A browser stream's first frame is a moment away: no name flashes
          up for it, only a spinner if it takes longer. */}
      {!picture && !blocked && (stream === null || wait !== "idle") ? (
        <div className="voice-video-placeholder">
          {wait === "idle" ? <span>{label}</span> : null}
          {wait === "loading" ? (
            <span role="status" className="voice-video-wait">
              <span className="voice-video-spinner" aria-hidden="true" />
              {t("tile.loading")}
            </span>
          ) : null}
          {wait === "stalled" ? (
            <>
              <span role="status">{t("tile.noPicture")}</span>
              {canReload ? (
                <Button size="sm" onClick={reload}>
                  {t("tile.reload")}
                </Button>
              ) : null}
            </>
          ) : null}
        </div>
      ) : null}
      {caption && !immersive ? (
        liveCaption ? (
          <figcaption className="voice-video-caption voice-live-caption">
            <span className="voice-live-caption-badge">{t("live.badge")}</span>
            <span className="voice-live-caption-name">{liveCaption.name}</span>
            {liveCaption.watchers}
          </figcaption>
        ) : (
          <figcaption className="voice-video-caption">{label}</figcaption>
        )
      ) : null}
      {sourceAudioNotice ? (
        <div className="voice-video-tags">
          <span
            role="status"
            className={`voice-video-sound${sourceAudioOn ? "" : " voice-video-sound--off"}`}
            title={sourceAudioNotice}
          >
            {sourceAudioOn ? (
              <SpeakerIcon size={12} />
            ) : (
              <SpeakerOffIcon size={12} />
            )}
            <span aria-hidden="true">
              {sourceAudioOn ? t("tile.withSound") : t("tile.withoutSound")}
            </span>
            <span className="sr-only">{sourceAudioNotice}</span>
          </span>
        </div>
      ) : null}
      {zooming.zoomed ? (
        <div
          className="voice-video-zoom"
          data-narrow={zooming.narrow || undefined}
        >
          <span role="status">
            {t("percent", { percent: zoomPercent(zoom.value) })}
          </span>
          <button
            type="button"
            onClick={() => {
              zoom.set(WHOLE);
              // The button goes with the zoom; the picture keeps the keys.
              figureRef.current?.focus({ preventScroll: true });
            }}
          >
            {t("tile.zoomReset")}
          </button>
        </div>
      ) : null}
      {immersive ? (
        <>
          <WatchStrip
            label={label}
            joined={joined}
            streamSound={streamSound}
            viewOwner={sourceWatch?.watching ? sourceWatch.owner : undefined}
            autoFocus={viewer}
            onStopWatching={
              stopWatching
                ? () => {
                    exitFullscreen();
                    stopWatching();
                  }
                : undefined
            }
            onExit={exitFullscreen}
          />
        </>
      ) : (
        <>
          <div className="voice-video-scrim" aria-hidden="true" />
          <div className="voice-video-actions">
            {sourceWatch?.watching && sourceWatch.owner ? (
              <LiveViewMenu userId={sourceWatch.owner} name={label} />
            ) : null}
            {sourceWatch?.watching ? (
              <IconButton
                size="sm"
                label={t("tile.stopWatching")}
                icon={<EyeOffIcon size={16} />}
                onClick={sourceWatch.toggle}
                className="voice-video-action"
              />
            ) : null}
            {spotlight &&
            streamSound &&
            !(sourceWatch && !sourceWatch.watching) ? (
              <StreamSoundAction />
            ) : null}
            {onTogglePin ? (
              <IconButton
                size="sm"
                label={t("tile.pin")}
                pressed={pinned}
                icon={<PinIcon size={16} />}
                onClick={onTogglePin}
                className="voice-video-action"
              />
            ) : null}
            {offersFullscreen ? (
              <IconButton
                size="sm"
                label={t("tile.fullscreen")}
                title={t("tile.fullscreenTitle")}
                data-fullscreen-toggle=""
                icon={<ExpandIcon size={16} />}
                onClick={() => void enterFullscreen()}
                className="voice-video-action"
              />
            ) : null}
          </div>
        </>
      )}
    </figure>
  );
}

/** Mute, deafen, the stream's sound, its picture quality, stop watching and
 * the way out, while the call bar is out of sight: over one picture or the
 * stage in full screen. */
export function WatchStrip({
  label,
  joined,
  streamSound,
  viewOwner,
  autoFocus,
  onStopWatching,
  onExit,
}: {
  label: string;
  joined: boolean;
  streamSound: boolean;
  /** Whose Live plays: its picture quality can be chosen. */
  viewOwner: string | undefined;
  autoFocus: boolean;
  onStopWatching: (() => void) | undefined;
  onExit: () => void;
}) {
  const t = useT(voice);
  return (
    <div
      className="voice-watch-strip"
      role="group"
      aria-label={t("tile.controlsLabel", { name: label })}
    >
      <strong className="voice-watch-strip-label">{label}</strong>
      {joined ? (
        <div className="voice-watch-strip-group">
          <VoiceAudioToggles />
        </div>
      ) : null}
      {streamSound ? <StreamVolume /> : null}
      {viewOwner ? (
        <LiveViewMenu userId={viewOwner} name={label} strip />
      ) : null}
      {onStopWatching ? (
        <button
          type="button"
          className="voice-watch-button"
          onClick={onStopWatching}
        >
          <EyeOffIcon size={16} />
          <span>{t("tile.stopWatching")}</span>
        </button>
      ) : null}
      <button
        type="button"
        className="voice-watch-button"
        data-viewer-close=""
        autoFocus={autoFocus}
        onClick={onExit}
      >
        <CollapseIcon size={16} />
        <span>{t("tile.exitFullscreen")}</span>
      </button>
    </div>
  );
}

/** The stream sound on and off, on the picture in front. */
function StreamSoundAction() {
  const t = useT(voice);
  const muted = useMediaSettings((s) => s.sourceAudioMuted);
  const patch = useMediaSettings((s) => s.patch);
  return (
    <IconButton
      size="sm"
      label={t("tile.muteLiveSound")}
      pressed={muted}
      icon={muted ? <SpeakerOffIcon size={16} /> : <SpeakerIcon size={16} />}
      onClick={() => patch({ sourceAudioMuted: !muted })}
      className="voice-video-action"
    />
  );
}

/** The stream sound's own volume, next to the picture it belongs to. */
function StreamVolume() {
  const t = useT(voice);
  const volume = useMediaSettings((s) => s.sourceAudioVolume);
  const muted = useMediaSettings((s) => s.sourceAudioMuted);
  const deafened = useVoice((s) => s.deafened);
  const patch = useMediaSettings((s) => s.patch);
  return (
    <div className="voice-watch-strip-group voice-watch-volume">
      <button
        type="button"
        aria-pressed={muted}
        aria-label={t("tile.muteLiveSound")}
        title={muted ? t("tile.unmuteLiveSound") : t("tile.muteLiveSound")}
        className={`voice-control voice-control-compact${muted ? " is-off" : ""}`}
        onClick={() => patch({ sourceAudioMuted: !muted })}
      >
        {muted ? <SpeakerOffIcon size={17} /> : <SpeakerIcon size={17} />}
      </button>
      <input
        type="range"
        min={0}
        max={PLAYBACK_SLIDER_MAX}
        value={playbackSliderPosition(volume)}
        style={
          {
            "--lr-range-value": playbackSliderFill(volume),
          } as CSSProperties
        }
        aria-label={t("tile.liveSoundVolume")}
        aria-valuetext={t("percent", { percent: Math.round(volume * 100) })}
        disabled={muted || deafened}
        onChange={(event) =>
          patch({
            sourceAudioVolume: playbackSliderVolume(Number(event.target.value)),
          })
        }
        className="lr-range"
      />
    </div>
  );
}
