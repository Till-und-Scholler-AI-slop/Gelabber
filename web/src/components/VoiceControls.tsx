// The call's controls: microphone, headset, camera, "Live gehen", the
// volumes while a Live plays, as icon buttons. In the call bar the
// microphone and the headset each carry a small arrow that opens the call
// settings (GEL-169). Each toggle keeps one name and says its state
// through aria-pressed; the icon shows the state, and media that is on
// sits on a pill: the camera accent, a Live red. A closed microphone or
// headset also says "Stumm" or "Taub". The tooltips (ui/Tooltip.tsx) say
// what a press does, with its shortcut. The click flips local state
// first. Leaving is the session's own button.
//
// Camera and Live start only where this client can capture
// (voice/capabilities.ts), Live only with the server's go_live, the camera
// only with its `camera`. On a phone, whose browser shares no screen, "Live
// gehen" says that instead (GEL-352). Stopping a Live is always offered.
// Whether a Live carries sound is decided in its menu. Without `speak`, or in
// a channel where only other roles speak, the microphone shows muted and
// locked (voice/voicePolicy.ts), as it does while a moderator muted the user;
// a moderator's deafen locks the headset the same way (GEL-145).

import {
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
} from "react";

import { translate, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import {
  CameraIcon,
  CameraOffIcon,
  ChevronIcon,
  EyeIcon,
  HeadsetIcon,
  HeadsetOffIcon,
  LiveIcon,
  MicIcon,
  MicOffIcon,
  ScreenIcon,
  SpeakerIcon,
  StopIcon,
} from "./Icons.tsx";
import { Button } from "./ui/Button.tsx";
import { Popover } from "./ui/Popover.tsx";
import { useTooltip } from "./ui/Tooltip.tsx";
import {
  retryMicrophone,
  pressCamera,
  renewLiveSeat,
  toggleDeafen,
  toggleMute,
  toggleShare,
  useVoice,
} from "../voice/session.ts";
import type { LiveSeat } from "../voice/voiceStore.ts";
import { useCapabilities } from "../voice/capabilities.ts";
import { LiveQuality } from "../voice/LiveQuality.tsx";
import { LiveSending } from "../voice/PictureStats.tsx";
import { switchLiveSource } from "../voice/liveSource.ts";
import { micLockHint, useVoicePolicy } from "../voice/voicePolicy.ts";
import { LiveWatchersPopover } from "../voice/LiveWatchers.tsx";
import { useLiveWatchers, watchersTitle } from "../voice/useLiveWatchers.ts";
import { formatNumber } from "../i18n/format.ts";
import { useUserId } from "../auth/scope.ts";
import type { ServerDetail } from "../servers/types.ts";
import { useInstallation } from "../pwa/install.ts";
import { useOpenMediaSettings } from "../voice/mediaSettingsLink.ts";
import {
  fromKeyboard,
  openCallSettings,
  openLivePanel,
  useCallSettings,
  useLivePanel,
  type CallSettingsTarget,
} from "../voice/callBar.ts";
import { MicrophoneTest } from "../voice/MicrophoneTest.tsx";
import { useSilentMic } from "../voice/silentMic.ts";
import {
  filterMismatch,
  useAudioProcessing,
} from "../voice/audioProcessing.ts";
import {
  CallSoundButton,
  MicrophoneSettings,
  OutputSettings,
} from "../voice/QuickCallSettings.tsx";
import { holdToTalk, usePushToTalk } from "../voice/pushToTalk.ts";
import { callTip } from "../voice/shortcuts.ts";
import {
  sharesSourceAudio,
  sourceAudioChoice,
  useCallShortcut,
  useMediaSettings,
  usePushToTalkKeyName,
} from "../voice/settings.ts";
import "../voice/room.css";

const BUTTON = "voice-control voice-control-compact";

/** Mute and deafen, for the call bar and wherever the call is watched. */
export function VoiceAudioToggles({
  className = BUTTON,
  words = false,
  settings = false,
}: {
  className?: string;
  /** "Stumm" or "Taub" beside a closed one's icon: the call bar's. The
   * fullscreen strip keeps to its icons, as the desktop app's does. */
  words?: boolean;
  /** An arrow after each that opens the call settings: the call bar's. */
  settings?: boolean;
}) {
  const t = useT(voice);
  const muted = useVoice((s) => s.muted);
  const deafened = useVoice((s) => s.deafened);
  const modMuted = useVoice((s) => s.modMuted);
  const modDeafened = useVoice((s) => s.modDeafened);
  const testMuted = useVoice((s) => s.testMuted);
  const mic = useVoice((s) => s.mic);
  const micOff = muted || deafened || modMuted || testMuted;
  const headsetOff = deafened || modDeafened;
  const pushToTalk = usePushToTalk((s) => s.active);
  // With push-to-talk the button shows the key at work: lit while it opens
  // the microphone, dimmed while it holds it closed.
  const talking = usePushToTalk((s) => s.active && s.open) && !micOff;
  const idle = mic === "ptt-idle" && !micOff;
  const pttKey = usePushToTalkKeyName();
  // A microphone that sends nothing keeps a mark, also after its notice was
  // put away (silentMic.ts); the tooltip says why.
  const silent = useSilentMic((s) => s.silent) && !micOff;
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
  const muteKeys = useCallShortcut("mute");
  const deafenKeys = useCallShortcut("deafen");
  const muteCall = callTip(
    "mute",
    micOff,
    muteKeys?.text ?? null,
    pushToTalk ? pttKey : null,
  );
  const muteTip = useTooltip(
    marked
      ? {
          label: muteCall.label,
          detail: [...marks, muteCall.detail].join(" · "),
        }
      : muteCall,
  );
  const deafenTip = useTooltip(
    modDeafened
      ? { label: t("moderation.deafened") }
      : callTip("deafen", deafened, deafenKeys?.text ?? null),
  );
  const policy = useVoicePolicy();
  const mayspeak = policy.speak && !modMuted && !testMuted;
  const lockHint = micLockHint(policy, modMuted);
  const lockTip = useTooltip({ label: lockHint });
  // Closed, each says so in a word beside its icon, as "Kein Mikrofon"
  // does: "Stumm", or "Taub" for both (Participant's order). The name
  // stays; aria-pressed carries the state.
  const toggle =
    mic === "unavailable" || mic === "denied" ? (
      <MicProblem
        className={className}
        denied={mic === "denied"}
        arrow={settings}
      />
    ) : (
      <>
        <button
          {...muteTip.trigger}
          type="button"
          aria-pressed={micOff}
          aria-label={t("controls.mute")}
          aria-keyshortcuts={muteKeys?.aria}
          onClick={() => toggleMute()}
          aria-description={marked ? marks.join(". ") : undefined}
          className={`${className}${micOff ? " is-off" : ""}${talking ? " is-talking" : ""}${idle ? " is-ptt-idle" : ""}${marked ? " has-dot" : ""}`}
        >
          {micOff ? <MicOffIcon size={17} /> : <MicIcon size={17} />}
          {marked ? (
            <span className="voice-control-dot" aria-hidden="true" />
          ) : null}
          {words && muted && !deafened ? (
            <span className="voice-control-text" aria-hidden="true">
              {t("controls.muted")}
            </span>
          ) : null}
          {pushToTalk && !micOff ? (
            <span className="voice-control-badge" aria-hidden="true">
              {t("controls.pttBadge")}
            </span>
          ) : null}
        </button>
        {muteTip.tooltip}
      </>
    );
  // The server lets the user only listen (GEL-84), a moderator muted them
  // (GEL-145), or the microphone test runs (GEL-170): muted, and no press
  // opens it.
  const locked = (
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
        {words && !deafened ? (
          <span className="voice-control-text" aria-hidden="true">
            {t("controls.muted")}
          </span>
        ) : null}
      </button>
      {lockTip.tooltip}
    </>
  );
  const microphone = mayspeak ? toggle : locked;
  const headset = (
    <>
      <button
        {...deafenTip.trigger}
        type="button"
        aria-pressed={headsetOff}
        aria-label={t("controls.deafen")}
        // A moderator's deafen: no press turns the headset back on.
        aria-disabled={modDeafened ? "true" : undefined}
        aria-description={modDeafened ? t("moderation.deafened") : undefined}
        aria-keyshortcuts={modDeafened ? undefined : deafenKeys?.aria}
        onClick={modDeafened ? undefined : () => toggleDeafen()}
        className={`${className}${headsetOff ? " is-off" : ""}`}
      >
        {headsetOff ? <HeadsetOffIcon size={17} /> : <HeadsetIcon size={17} />}
        {words && headsetOff ? (
          <span className="voice-control-text" aria-hidden="true">
            {t("controls.deafened")}
          </span>
        ) : null}
      </button>
      {deafenTip.tooltip}
    </>
  );
  if (!settings)
    return (
      <>
        {microphone}
        {headset}
      </>
    );
  return (
    <>
      <span className="voice-control-split">
        {microphone}
        <CallSettingsArrow target="microphone" className={className} />
      </span>
      <span className="voice-control-split">
        {headset}
        <CallSettingsArrow target="speaker" className={className} />
      </span>
    </>
  );
}

/** The small arrow beside the microphone or the headset: that one's
 * settings without leaving the stage. The microphone's: device, level,
 * gain, how it opens, noise filter and its test; the headset's: speaker
 * and the volumes. Both link to the full settings. */
function CallSettingsArrow({
  target,
  className,
}: {
  target: CallSettingsTarget;
  className: string;
}) {
  const t = useT(voice);
  const open = useCallSettings((s) => s.open === target);
  const keyboard = useCallSettings((s) => s.keyboard);
  const [testing, setTesting] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const label = t(
    target === "microphone"
      ? "controls.inputSettings"
      : "controls.outputSettings",
  );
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
        className={`${className} voice-control-more`}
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
        className="voice-quick-settings"
      >
        {target === "microphone" ? (
          <MicrophoneSettings
            focusField={keyboard}
            onMore={close}
            onTest={() => {
              close();
              setTesting(true);
            }}
          />
        ) : (
          <OutputSettings focusField={keyboard} onMore={close} />
        )}
      </Popover>
      {testing ? <MicrophoneTest onClose={() => setTesting(false)} /> : null}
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
  arrow,
}: {
  className: string;
  denied: boolean;
  /** The call bar's arrow beside it opens the microphone's settings. */
  arrow: boolean;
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
              if (arrow) openCallSettings("microphone", fromKeyboard(event));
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

type LiveProps = {
  /** This server lets the user go live (`go_live`). */
  canLive?: boolean;
};

export function VoiceControls({
  canLive = false,
  streamSound = false,
  server,
}: LiveProps & {
  /** Someone's Live plays here, so its sound gets a control of its own. */
  streamSound?: boolean;
  /** The call's server: the own Live's watchers by name. */
  server?: ServerDetail;
}) {
  const t = useT(voice);
  const camera = useVoice((s) => s.camera);
  const capable = useCapabilities();
  const allowsCamera = useVoicePolicy().camera;
  const cameraKeys = useCallShortcut("camera");
  const cameraTip = useTooltip({
    label: camera ? t("controls.cameraOff") : t("controls.cameraOn"),
    detail: cameraKeys?.text,
  });

  return (
    <div className="voice-controls voice-controls-compact">
      <VoiceAudioToggles words settings />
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
      {streamSound ? <CallSoundButton className={BUTTON} /> : null}
    </div>
  );
}

/** Why going live is not on offer now, if it is not: the right is missing,
 * or it came after the seat was taken (GEL-234). */
function liveUnavailable(canLive: boolean, seat: LiveSeat): string | null {
  if (!canLive) return translate(voice, "live.notAllowed");
  if (seat === "ready") return null;
  return translate(
    voice,
    seat === "renewing" ? "live.rejoining" : "live.rejoinNeeded",
  );
}

/** "Live gehen" on a phone (GEL-352): unavailable, but a press says where it
 * works. It gives way first where the bar is too narrow (room.css). */
function LiveNeedsComputer() {
  const t = useT(voice);
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const label = t("live.computerOnly");
  const tip = useTooltip({ label, disabled: open });
  return (
    <span className="voice-live-spare">
      <span className="voice-live-spare-room">
        <button
          {...tip.trigger}
          ref={anchor}
          type="button"
          aria-disabled="true"
          aria-label={label}
          aria-haspopup="dialog"
          aria-expanded={open}
          onClick={() => setOpen((value) => !value)}
          className={BUTTON}
        >
          <LiveIcon size={17} />
        </button>
      </span>
      {tip.tooltip}
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label={t("live.goLive")}
        placement="top-end"
        className="voice-live-computer"
      >
        <p>{t("live.needsComputer")}</p>
      </Popover>
    </span>
  );
}

/** "Live gehen": a screen or window, seen by everyone in the voice channel,
 * several people at once. Where a Live can carry sound it is a menu, so
 * that choice is in sight before the picker opens; otherwise one toggle.
 * While live a press lists who watches, with "Live beenden" and, where a
 * Live can carry sound, that switch, then the quality and what is sent; the
 * button beside it ends the Live at once. One Live button in every state, so
 * focus stays on it when a Live starts or ends. */
function LiveControl({
  canLive = false,
  server,
}: LiveProps & { server?: ServerDetail }) {
  const t = useT(voice);
  const live = useVoice((s) => s.sharing);
  const sourceRuns = useVoice((s) => Boolean(s.localScreen));
  const serverId = useVoice((s) => s.serverId) ?? "";
  const channelId = useVoice((s) => s.channelId) ?? "";
  const channelName = useVoice((s) => s.channelName) ?? t("call.voiceChannel");
  const me = useUserId();
  const capable = useCapabilities();
  const securePhone = useInstallation((s) => s.mobile && s.secure);
  const seat = useVoice((s) => s.liveSeat);
  const liveKeys = useCallShortcut("live");
  const panel = live ? "watchers" : "menu";
  const open = useLivePanel((s) => s.open === panel);
  const close = () => openLivePanel(null);
  // A Live that starts or ends elsewhere (the browser's own stop) closes
  // whichever list was open: the other state has a different one. So does
  // the end of the call.
  useEffect(() => () => openLivePanel(null), [live]);
  const anchor = useRef<HTMLButtonElement>(null);
  const list = useLiveWatchers({
    serverId,
    channelId,
    owner: me,
    members: server?.members,
  });
  const count = list.watching.length;
  // The button opens a menu: going live, keeping text sharp and, where a
  // Live can carry sound, that switch.
  const tip = useTooltip(
    live
      ? {
          label: t("live.youAreLiveWatchers", {
            watchers: watchersTitle(t, count),
          }),
          disabled: open,
        }
      : {
          label: t("live.goLive"),
          detail: liveKeys?.text,
          disabled: open,
        },
  );
  const endTip = useTooltip({
    label: t("live.end"),
    detail: liveKeys?.text,
  });
  if (!live && !capable.screen)
    return securePhone ? <LiveNeedsComputer /> : null;
  const reason = live ? null : liveUnavailable(canLive, seat);
  return (
    <span className="voice-control-split">
      <button
        {...tip.trigger}
        ref={anchor}
        type="button"
        aria-pressed={live}
        aria-label={t("live.goLive")}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-keyshortcuts={live ? undefined : liveKeys?.aria}
        onClick={() => openLivePanel(open ? null : panel)}
        className={`${BUTTON}${live ? " voice-control-live" : ""}${reason ? " opacity-50" : ""}`}
      >
        <LiveIcon size={17} />
        <span className="voice-control-text">{t("live.badge")}</span>
        {live ? (
          <span className="voice-control-watchers">
            <EyeIcon size={15} />
            {formatNumber(count)}
          </span>
        ) : null}
        <ChevronIcon size={12} className="voice-control-caret" />
      </button>
      {tip.tooltip}
      {live ? (
        <>
          <button
            {...endTip.trigger}
            type="button"
            aria-label={t("live.end")}
            aria-keyshortcuts={liveKeys?.aria}
            onClick={() => {
              anchor.current?.focus({ preventScroll: true });
              toggleShare();
            }}
            className={BUTTON}
          >
            <StopIcon size={17} />
            <span
              className="voice-control-text voice-control-end-text"
              aria-hidden="true"
            >
              {t("live.endShort")}
            </span>
          </button>
          {endTip.tooltip}
        </>
      ) : null}
      {live ? (
        <LiveWatchersPopover
          open={open}
          onClose={close}
          anchor={anchor}
          placement="top-end"
          own
          ownerName=""
          channelName={channelName}
          list={list}
          extra={
            <>
              {capable.screen && sourceRuns ? (
                <SwitchSourceButton onPress={close} />
              ) : null}
              <KeepSharpSwitch role="switch" />
              <PreviewSwitch role="switch" />
              {capable.appAudio ? <ShareSoundSwitch role="switch" /> : null}
              <LiveQuality>
                <LiveSending watchers={count} />
              </LiveQuality>
            </>
          }
        />
      ) : (
        <Popover
          open={open}
          onClose={close}
          anchor={anchor}
          label={t("live.goLive")}
          placement="top-end"
          className="voice-share-menu"
        >
          <LiveMenuItems canLive={canLive} onDone={close} />
          <LiveQuality />
        </Popover>
      )}
    </span>
  );
}

/** Up, down, Home and End walk the entries, as in any menu. */
function walkMenu(event: KeyboardEvent<HTMLElement>): void {
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  const items = [
    ...event.currentTarget.querySelectorAll<HTMLElement>(
      '[role="menuitem"], [role="menuitemcheckbox"]',
    ),
  ];
  if (items.length === 0) return;
  event.preventDefault();
  const at = items.indexOf(document.activeElement as HTMLElement);
  const next =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? items.length - 1
        : (at + (event.key === "ArrowDown" ? 1 : -1) + items.length) %
          items.length;
  items[next]?.focus();
}

function MenuEntry({
  ref,
  icon,
  label,
  hint,
  disabled = false,
  danger = false,
  onSelect,
}: {
  ref?: Ref<HTMLButtonElement>;
  icon: ReactNode;
  label: string;
  hint?: string;
  disabled?: boolean;
  danger?: boolean;
  onSelect: () => void;
}) {
  const hintId = useId();
  return (
    <button
      ref={ref}
      type="button"
      role="menuitem"
      aria-label={label}
      aria-disabled={disabled ? "true" : undefined}
      aria-describedby={hint ? hintId : undefined}
      onClick={disabled ? undefined : onSelect}
      className={`voice-menu-item${danger ? " is-danger" : ""}`}
    >
      {icon}
      <span>
        <strong>{label}</strong>
        {hint ? <small id={hintId}>{hint}</small> : null}
      </span>
    </button>
  );
}

/** The entries of the Live menu: going live or ending it, "Neu beitreten"
 * where the seat needs that first, then whether a Live carries sound. */
export function LiveMenuItems({
  canLive = false,
  onDone = () => {},
}: LiveProps & { onDone?: () => void }) {
  const t = useT(voice);
  const live = useVoice((s) => s.sharing);
  const capable = useCapabilities();
  const seat = useVoice((s) => s.liveSeat);
  const reason = liveUnavailable(canLive, seat);
  const goLive = useRef<HTMLButtonElement>(null);
  const done = (action: () => void) => () => {
    onDone();
    action();
  };

  return (
    <div
      role="menu"
      aria-label={t("live.goLive")}
      className="voice-menu"
      onKeyDown={walkMenu}
    >
      {live ? (
        <MenuEntry
          icon={<LiveIcon size={17} />}
          label={t("live.end")}
          danger
          onSelect={done(toggleShare)}
        />
      ) : (
        <MenuEntry
          ref={goLive}
          icon={<LiveIcon size={17} />}
          label={t("live.goLive")}
          hint={reason ?? t("live.hint")}
          disabled={reason !== null}
          onSelect={done(toggleShare)}
        />
      )}
      {!live && canLive && seat === "outdated" ? (
        <MenuEntry
          icon={<SpeakerIcon size={17} />}
          label={t("live.rejoin")}
          hint={t("live.rejoinHint")}
          onSelect={() => {
            goLive.current?.focus();
            renewLiveSeat();
          }}
        />
      ) : null}
      <div role="separator" className="voice-menu-separator" />
      <KeepSharpSwitch role="menuitemcheckbox" />
      <PreviewSwitch role="menuitemcheckbox" />
      {capable.appAudio ? <ShareSoundSwitch role="menuitemcheckbox" /> : null}
    </div>
  );
}

/** "Quelle wechseln" (GEL-212): the picker again, for another screen or
 * window in the running Live. */
function SwitchSourceButton({ onPress }: { onPress: () => void }) {
  const t = useT(voice);
  return (
    <button
      type="button"
      className="voice-menu-item voice-watchers-source"
      onClick={() => {
        onPress();
        void switchLiveSource();
      }}
    >
      <ScreenIcon size={16} />
      <span>
        <strong>{t("live.switchSource")}</strong>
      </span>
    </button>
  );
}

/** "Text scharf halten" (GEL-26): whether a Live keeps its resolution and
 * lowers the frame rate on a tight connection, or the other way round. It
 * applies at once, also to a running Live. */
export function KeepSharpSwitch({
  role,
}: {
  role: "menuitemcheckbox" | "switch";
}) {
  const t = useT(voice);
  const screenMode = useMediaSettings((s) => s.screenMode);
  const patch = useMediaSettings((s) => s.patch);
  const hintId = useId();
  const sharp = screenMode === "sharp";
  return (
    <button
      type="button"
      role={role}
      aria-label={t("live.keepSharp")}
      aria-checked={sharp}
      aria-describedby={hintId}
      onClick={() => patch({ screenMode: sharp ? "smooth" : "sharp" })}
      className="voice-menu-item voice-menu-switch"
    >
      <span>
        <strong>{t("live.keepSharp")}</strong>
        <small id={hintId}>
          {sharp ? t("live.keepSharpOn") : t("live.keepSharpOff")}
        </small>
      </span>
      <span className="voice-menu-switch-track" aria-hidden="true" />
    </button>
  );
}

/** "Vorschaubild zeigen" (GEL-222): whether members see a picture of the own
 * Live before they join. */
function PreviewSwitch({ role }: { role: "menuitemcheckbox" | "switch" }) {
  const t = useT(voice);
  const on = useMediaSettings((s) => s.livePreview);
  const patch = useMediaSettings((s) => s.patch);
  const hintId = useId();
  return (
    <button
      type="button"
      role={role}
      aria-label={t("live.preview")}
      aria-checked={on}
      aria-describedby={hintId}
      onClick={() => patch({ livePreview: !on })}
      className="voice-menu-item voice-menu-switch"
    >
      <span>
        <strong>{t("live.preview")}</strong>
        <small id={hintId}>{t("live.previewHint")}</small>
      </span>
      <span className="voice-menu-switch-track" aria-hidden="true" />
    </button>
  );
}

/** "Ton mitsenden": whether a Live carries sound. An entry of the Live menu,
 * or a switch in the own Live's list of watchers. */
export function ShareSoundSwitch({
  role,
}: {
  role: "menuitemcheckbox" | "switch";
}) {
  const t = useT(voice);
  const localScreen = useVoice((s) => s.localScreen);
  const sourceAudio = useVoice((s) => s.sourceAudio);
  const sourceAudioShare = useMediaSettings((s) => s.sourceAudioShare);
  const patch = useMediaSettings((s) => s.patch);
  const soundHintId = useId();
  const sound = sharesSourceAudio({ sourceAudioShare });
  // A browser hands sound over in its picker only: switched on during a
  // Live, it comes with the next one.
  const nextLive = sound && localScreen && sourceAudio.s === "off";
  const soundHint = nextLive
    ? t("live.soundHintNextLive")
    : t("live.soundHint");
  return (
    <button
      type="button"
      role={role}
      aria-label={t("live.shareSound")}
      aria-checked={sound}
      aria-describedby={soundHintId}
      onClick={() => patch({ sourceAudioShare: sourceAudioChoice(!sound) })}
      className="voice-menu-item voice-menu-switch"
    >
      <span>
        <strong>{t("live.shareSound")}</strong>
        <small id={soundHintId}>{soundHint}</small>
      </span>
      <span className="voice-menu-switch-track" aria-hidden="true" />
    </button>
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
        event.currentTarget.setPointerCapture?.(event.pointerId);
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
