// The call's controls: the microphone, the headset, the camera and the Live
// button (voice/LiveControl.tsx). Each toggle keeps one name and says its
// state through aria-pressed; the icon shows it. The tooltips
// (ui/Tooltip.tsx) say what a press does, with its shortcut. The click flips
// local state first. Leaving is the session's own button.
//
// The camera starts only where this client can capture
// (voice/capabilities.ts) and the server allows it. Without `speak`, or in a
// channel where only other roles speak, the microphone shows muted and locked
// (voice/voicePolicy.ts), as it does while a moderator muted the user; a
// moderator's deafen locks the headset the same way (GEL-145).

import { useEffect, useRef, useState, type ReactNode } from "react";

import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import {
  CameraIcon,
  CameraOffIcon,
  ChevronIcon,
  HeadsetIcon,
  HeadsetOffIcon,
  MicIcon,
  MicOffIcon,
} from "./Icons.tsx";
import { Button } from "./ui/Button.tsx";
import { Popover } from "./ui/Popover.tsx";
import { useTooltip } from "./ui/Tooltip.tsx";
import {
  retryMicrophone,
  pressCamera,
  toggleDeafen,
  toggleMute,
  useVoice,
} from "../voice/session.ts";
import { isDmTopic } from "../messages/notify.ts";
import { useCapabilities } from "../voice/capabilities.ts";
import { BoardControl } from "../voice/BoardControl.tsx";
import { LiveControl } from "../voice/LiveControl.tsx";
import { Mixer } from "../voice/Mixer.tsx";
import { useOwnLevel } from "../voice/speaking.ts";
import { micLockHint, useVoicePolicy } from "../voice/voicePolicy.ts";
import type { ServerDetail } from "../servers/types.ts";
import { useOpenMediaSettings } from "../voice/mediaSettingsLink.ts";
import {
  fromKeyboard,
  openCallSettings,
  useCallSettings,
  type CallSettingsTarget,
} from "../voice/callBar.ts";
import { useSilentMic } from "../voice/silentMic.ts";
import {
  filterMismatch,
  useAudioProcessing,
} from "../voice/audioProcessing.ts";
import { MicrophoneSettings } from "../voice/QuickCallSettings.tsx";
import { holdToTalk, usePushToTalk } from "../voice/pushToTalk.ts";
import { callTip } from "../voice/shortcuts.ts";
import {
  useCallShortcut,
  useMediaSettings,
  usePushToTalkKeyName,
} from "../voice/settings.ts";
import "../voice/room.css";

const BUTTON = "voice-control voice-control-compact";

/** Mute and deafen wherever the call is watched. */
export function VoiceAudioToggles({
  className = BUTTON,
}: {
  className?: string;
}) {
  return (
    <>
      <MicrophoneButton className={className} />
      <HeadsetButton className={className} />
    </>
  );
}

/** The call bar's microphone: twice as wide as the rest, filled with what it
 * sends, its settings behind the angle at its end. */
function CallMicrophone() {
  const t = useT(voice);
  const off = useVoice(
    (s) =>
      s.muted ||
      s.deafened ||
      s.modMuted ||
      s.testMuted ||
      s.mic === "unavailable" ||
      s.mic === "denied",
  );
  const { speak } = useVoicePolicy();
  return (
    <span
      className={`voice-control-split voice-control-mic${off || !speak ? " is-off" : ""}`}
      data-part="microphone"
    >
      <OwnLevel />
      <MicrophoneButton className={BUTTON} words />
      <SettingsArrow target="microphone" label={t("controls.inputSettings")}>
        {(keyboard, close) => (
          <MicrophoneSettings focusField={keyboard} onMore={close} />
        )}
      </SettingsArrow>
    </span>
  );
}

function CallHeadset({ server }: { server?: ServerDetail }) {
  const t = useT(voice);
  const off = useVoice((s) => s.deafened || s.modDeafened);
  return (
    <span
      className={`voice-control-split${off ? " is-off" : ""}`}
      data-part="headset"
    >
      <HeadsetButton className={BUTTON} />
      <SettingsArrow
        target="speaker"
        label={t("controls.outputSettings")}
        className="voice-mixer-popover"
      >
        {(keyboard, close) => (
          <Mixer server={server} focusField={keyboard} onClose={close} />
        )}
      </SettingsArrow>
    </span>
  );
}

/** The own voice in the button, a fill that follows it (speaking.ts). */
function OwnLevel() {
  const level = useOwnLevel((s) => s.level);
  return (
    <span
      className="voice-own-level"
      style={{ scale: `${level / 100} 1` }}
      aria-hidden="true"
    />
  );
}

/** One name in every state; aria-pressed says whether it is closed, and in
 * the bar a word beside the icon. */
function MicrophoneButton({
  className,
  words = false,
}: {
  className: string;
  words?: boolean;
}) {
  const t = useT(voice);
  const muted = useVoice((s) => s.muted);
  const deafened = useVoice((s) => s.deafened);
  const modMuted = useVoice((s) => s.modMuted);
  const testMuted = useVoice((s) => s.testMuted);
  const mic = useVoice((s) => s.mic);
  const off = muted || deafened || modMuted || testMuted;
  const pushToTalk = usePushToTalk((s) => s.active);
  // With push-to-talk the button shows the key at work: lit while it opens
  // the microphone, dimmed while it holds it closed.
  const talking = usePushToTalk((s) => s.active && s.open) && !off;
  const idle = mic === "ptt-idle" && !off;
  const pttKey = usePushToTalkKeyName();
  // A microphone that sends nothing keeps a mark, also after its bubble was
  // put away (silentMic.ts); the tooltip says why.
  const silent = useSilentMic((s) => s.silent) && !off;
  // So does a noise filter that runs other than chosen (GEL-233); the
  // microphone's settings say which and why.
  const chosenFilter = useMediaSettings((s) => s.processingMode);
  const filterFallback = useAudioProcessing(
    (info) => filterMismatch(chosenFilter, info) !== null,
  );
  const marks = [
    silent ? t("controls.micSilent") : null,
    filterFallback ? t("controls.filterFallback") : null,
  ].filter((mark) => mark !== null);
  const marked = marks.length > 0;
  const keys = useCallShortcut("mute");
  const call = callTip(
    "mute",
    off,
    keys?.text ?? null,
    pushToTalk ? pttKey : null,
  );
  const tip = useTooltip(
    marked
      ? { label: call.label, detail: [...marks, call.detail].join(" · ") }
      : call,
  );
  const policy = useVoicePolicy();
  const lockHint = micLockHint(policy, modMuted);
  const lockTip = useTooltip({ label: lockHint });
  const word = (text: string) =>
    words ? (
      <span className="voice-control-text" aria-hidden="true">
        {text}
      </span>
    ) : null;
  // The server lets the user only listen (GEL-84), a moderator muted them
  // (GEL-145), or the microphone test runs (GEL-170): muted, and no press
  // opens it.
  if (!policy.speak || modMuted || testMuted)
    return (
      <>
        <button
          {...lockTip.trigger}
          type="button"
          aria-pressed
          aria-disabled="true"
          aria-label={t("controls.mute")}
          aria-description={lockHint}
          className={`${className} is-off`}
        >
          <MicOffIcon size={17} />
          {word(t("controls.muted"))}
        </button>
        {lockTip.tooltip}
      </>
    );
  if (mic === "unavailable" || mic === "denied")
    return (
      <MicProblem className={className} denied={mic === "denied"} bar={words} />
    );
  return (
    <>
      <button
        {...tip.trigger}
        type="button"
        aria-pressed={off}
        aria-label={t("controls.mute")}
        aria-keyshortcuts={keys?.aria}
        onClick={() => toggleMute()}
        aria-description={marked ? marks.join(". ") : undefined}
        className={`${className}${off ? " is-off" : ""}${talking ? " is-talking" : ""}${idle ? " is-ptt-idle" : ""}${marked ? " has-dot" : ""}`}
      >
        {off ? <MicOffIcon size={17} /> : <MicIcon size={17} />}
        {marked ? (
          <span className="voice-control-dot" aria-hidden="true" />
        ) : null}
        {word(off ? t("controls.muted") : t("controls.microphone"))}
        {pushToTalk && !off ? (
          <span className="voice-control-badge" aria-hidden="true">
            {t("controls.pttBadge")}
          </span>
        ) : null}
      </button>
      {tip.tooltip}
    </>
  );
}

function HeadsetButton({ className }: { className: string }) {
  const t = useT(voice);
  const deafened = useVoice((s) => s.deafened);
  // A moderator's deafen: no press turns the headset back on.
  const locked = useVoice((s) => s.modDeafened);
  const off = deafened || locked;
  const keys = useCallShortcut("deafen");
  const tip = useTooltip(
    locked
      ? { label: t("moderation.deafened") }
      : callTip("deafen", deafened, keys?.text ?? null),
  );
  return (
    <>
      <button
        {...tip.trigger}
        type="button"
        aria-pressed={off}
        aria-label={t("controls.deafen")}
        aria-disabled={locked ? "true" : undefined}
        aria-description={locked ? t("moderation.deafened") : undefined}
        aria-keyshortcuts={locked ? undefined : keys?.aria}
        onClick={locked ? undefined : () => toggleDeafen()}
        className={`${className}${off ? " is-off" : ""}`}
      >
        {off ? <HeadsetOffIcon size={17} /> : <HeadsetIcon size={17} />}
      </button>
      {tip.tooltip}
    </>
  );
}

/** The angle at the end of the microphone or the headset, and what it
 * opens. */
function SettingsArrow({
  target,
  label,
  className = "",
  children,
}: {
  target: CallSettingsTarget;
  label: string;
  className?: string;
  children: (keyboard: boolean, close: () => void) => ReactNode;
}) {
  const open = useCallSettings((s) => s.open === target);
  const keyboard = useCallSettings((s) => s.keyboard);
  const anchor = useRef<HTMLButtonElement>(null);
  const tip = useTooltip({ label, disabled: open });
  const close = () => {
    if (useCallSettings.getState().open === target) openCallSettings(null);
  };
  // The next call does not open with what this one left open.
  useEffect(
    () => () => {
      if (useCallSettings.getState().open === target) openCallSettings(null);
    },
    [target],
  );
  return (
    <>
      <button
        {...tip.trigger}
        ref={anchor}
        type="button"
        aria-label={label}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={(event) =>
          openCallSettings(open ? null : target, fromKeyboard(event))
        }
        className={`${BUTTON} voice-control-more`}
      >
        <ChevronIcon size={12} className="voice-control-caret" />
      </button>
      {tip.tooltip}
      <Popover
        open={open}
        onClose={close}
        anchor={anchor}
        label={label}
        placement="top-end"
        className={`voice-quick-settings ${className}`}
      >
        {children(keyboard, close)}
      </Popover>
    </>
  );
}

/** A microphone the call goes on without: says so, and pressing it says
 * why and offers to try again instead of muting nothing. "Mikrofon
 * wählen" opens the microphone's settings at its arrow where the bar has
 * one, as the silent microphone's notice does; the full settings
 * elsewhere (GEL-515). */
function MicProblem({
  className,
  denied,
  bar,
}: {
  className: string;
  denied: boolean;
  /** In the call bar: the angle beside it opens the microphone's settings,
   * and the bubble over it says the same unasked. */
  bar: boolean;
}) {
  const t = useT(voice);
  const tc = useT(common);
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const openSettings = useOpenMediaSettings();
  const tip = useTooltip({ label: t("mic.none"), disabled: open });
  return (
    <>
      <button
        {...tip.trigger}
        ref={anchor}
        type="button"
        aria-label={t("mic.none")}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
        className={`${className} voice-control-mic-problem`}
      >
        <MicOffIcon size={17} />
        <span className="voice-control-dot" aria-hidden="true" />
        <span className="voice-control-text">{t("mic.none")}</span>
      </button>
      {tip.tooltip}
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label={t("mic.none")}
        placement="top-start"
        className="voice-mic-problem"
      >
        <p>{!denied ? t("mic.notFound") : t("mic.blocked")}</p>
        <div className="voice-mic-problem-actions">
          <Button
            size="sm"
            onClick={() => {
              setOpen(false);
              retryMicrophone();
            }}
          >
            {tc("tryAgain")}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={(event) => {
              setOpen(false);
              if (bar) openCallSettings("microphone", fromKeyboard(event));
              else openSettings("audio");
            }}
          >
            {t("mic.choose")}
          </Button>
        </div>
      </Popover>
    </>
  );
}

export function VoiceControls({
  canLive = false,
  server,
}: {
  /** This server lets the user go live (`go_live`). */
  canLive?: boolean;
  /** The call's server: its people by name. */
  server?: ServerDetail;
}) {
  const t = useT(voice);
  const camera = useVoice((s) => s.camera);
  const channelId = useVoice((s) => s.channelId);
  const capable = useCapabilities();
  const allowsCamera = useVoicePolicy().camera;
  const cameraKeys = useCallShortcut("camera");
  const cameraTip = useTooltip({
    label: camera ? t("controls.cameraOff") : t("controls.cameraOn"),
    detail: cameraKeys?.text,
  });

  return (
    <div className="voice-controls voice-controls-compact">
      <CallMicrophone />
      <CallHeadset server={server} />
      {allowsCamera && (camera || capable.camera) ? (
        <>
          <button
            {...cameraTip.trigger}
            type="button"
            aria-pressed={camera}
            aria-label={t("controls.camera")}
            aria-keyshortcuts={cameraKeys?.aria}
            onClick={() => pressCamera()}
            className={`${BUTTON}${camera ? " is-on" : ""}`}
          >
            {camera ? <CameraIcon size={17} /> : <CameraOffIcon size={17} />}
          </button>
          {cameraTip.tooltip}
        </>
      ) : null}
      <LiveControl canLive={canLive} server={server} />
      {server && channelId && !isDmTopic(server.id, channelId) ? (
        <BoardControl serverId={server.id} channelId={channelId} />
      ) : null}
    </div>
  );
}

/** Push-to-talk on a touch screen, which has no key to hold: a button to
 * hold instead. */
export function HoldToTalk() {
  const t = useT(voice);
  const held = usePushToTalk((s) => s.held);
  const release = () => holdToTalk(false);
  return (
    <button
      type="button"
      className={`voice-hold-to-talk${held ? " is-held" : ""}`}
      onPointerDown={(event) => {
        event.currentTarget.setPointerCapture(event.pointerId);
        holdToTalk(true);
      }}
      onPointerUp={release}
      onPointerCancel={release}
      onLostPointerCapture={release}
      onKeyDown={(event) => {
        if ((event.key === " " || event.key === "Enter") && !event.repeat) {
          event.preventDefault();
          holdToTalk(true);
        }
      }}
      onKeyUp={(event) => {
        if (event.key === " " || event.key === "Enter") release();
      }}
      onBlur={release}
      onContextMenu={(event) => event.preventDefault()}
    >
      <MicIcon size={18} />
      {held ? t("holdToTalk.talking") : t("holdToTalk.hold")}
    </button>
  );
}
