// The quick call settings. Before a call the voice page's gear opens
// devices, the two volumes and how the microphone opens; in a call the
// arrows beside the call bar's microphone and headset (VoiceControls.tsx)
// open what belongs to each: the microphone's settings with its level,
// gain, noise filter and test, and the speaker with the volumes.
// Everything else stays in the full settings, linked at the bottom. While
// a Live plays, the call bar adds a speaker for the Live's sound: its mute
// and the way back to a hidden floating view. The volumes live only in the
// headset's arrow (GEL-515, F20).

import {
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";

import {
  dialogFocusWhen,
  dialogInitialFocus,
} from "../components/dialogFocus.ts";
import {
  GearIcon,
  ScreenIcon,
  SpeakerIcon,
  SpeakerOffIcon,
  WarningIcon,
} from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { Select } from "../components/ui/Select.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useTooltip } from "../components/ui/Tooltip.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import {
  filterMismatch,
  useAudioProcessing,
  type ProcessingInfo,
} from "./audioProcessing.ts";
import { NoiseFilterFallback } from "./NoiseFilterFallback.tsx";
import { canChooseSpeaker, useCapabilities } from "./capabilities.ts";
import { useOpenMediaSettings } from "./mediaSettingsLink.ts";
import {
  deviceChoices,
  needsDeviceLabels,
  onlyDevice,
  useMediaDevices,
} from "./devices.ts";
import { showFloatingLive, useFloatingLive } from "./floatingLive.ts";
import { createMicrophoneSession, sentLevelMeter } from "./microphone.ts";
import type { VoiceInputMode } from "./pushToTalk.ts";
import { useVoice, voiceMicrophones } from "./session.ts";
import { pushToTalkBinding } from "./shortcuts.ts";
import { useSilentMic } from "./silentMic.ts";
import { useVoicePolicy } from "./voicePolicy.ts";
import {
  AUDIO_PROCESSING,
  PLAYBACK_SLIDER_MAX,
  asProcessingMode,
  playbackSliderFill,
  playbackSliderPosition,
  playbackSliderVolume,
  useMediaSettings,
  type AudioProcessingMode,
} from "./settings.ts";
import "./room.css";

/** The gear that opens the quick settings. */
export function QuickCallSettingsButton({
  className,
  variant = "ghost",
}: {
  className?: string;
  variant?: "ghost" | "secondary";
}) {
  const t = useT(voiceSettings);
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const tip = useTooltip({ label: t("quick.callSettings"), disabled: open });
  return (
    <>
      <IconButton
        {...tip.trigger}
        ref={anchor}
        variant={variant}
        label={t("quick.callSettings")}
        title={false}
        aria-haspopup="dialog"
        aria-expanded={open}
        icon={<GearIcon size={17} />}
        onClick={() => setOpen((value) => !value)}
        className={className}
      />
      {tip.tooltip}
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label={t("quick.callSettings")}
        placement="top-end"
        className="voice-quick-settings"
      >
        <QuickCallSettings onMore={() => setOpen(false)} />
      </Popover>
    </>
  );
}

/** The speaker in the call bar while someone's Live plays here: the Live
 * sound's mute and, while the viewer hid the floating view, the way back.
 * The volumes are the headset arrow's (OutputSettings). */
export function CallSoundButton({ className }: { className?: string }) {
  const t = useT(voiceSettings);
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const muted = useMediaSettings((s) => s.sourceAudioMuted);
  const tip = useTooltip({ label: t("output.liveSound"), disabled: open });
  return (
    <>
      <IconButton
        {...tip.trigger}
        ref={anchor}
        label={t("output.liveSound")}
        title={false}
        aria-haspopup="dialog"
        aria-expanded={open}
        icon={muted ? <SpeakerOffIcon size={17} /> : <SpeakerIcon size={17} />}
        onClick={() => setOpen((value) => !value)}
        className={`${className ?? ""}${muted ? " is-off" : ""}`}
      />
      {tip.tooltip}
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label={t("output.liveSound")}
        placement="top-end"
        className="voice-quick-settings voice-quick-sound"
      >
        <div className="voice-quick">
          <Switch
            label={t("output.muteLiveSound")}
            checked={muted}
            onChange={(event) =>
              useMediaSettings
                .getState()
                .patch({ sourceAudioMuted: event.target.checked })
            }
          />
        </div>
        <ShowFloatingLive onShow={() => setOpen(false)} />
      </Popover>
    </>
  );
}

/** While the viewer hid a watched Live's floating view: the way back,
 * next to that Live's sound (floatingLive.ts). */
function ShowFloatingLive({ onShow }: { onShow: () => void }) {
  const t = useT(voice);
  const hidden = useFloatingLive((s) => s.hidden);
  const floats = useMediaSettings((s) => s.liveFloat);
  if (hidden === null || !floats) return null;
  return (
    <Button
      variant="ghost"
      size="sm"
      icon={<ScreenIcon size={16} />}
      className="voice-quick-more"
      onClick={() => {
        onShow();
        showFloatingLive();
      }}
    >
      {t("float.show")}
    </Button>
  );
}

export function CallSound({ focus = false }: { focus?: boolean }) {
  const t = useT(voiceSettings);
  const ids = useId();
  const settings = useMediaSettings();
  const deafened = useVoice((s) => s.deafened);
  const muted = settings.sourceAudioMuted;
  return (
    <div className="voice-quick">
      <Volume
        id={`${ids}-voices`}
        label={t("output.calls")}
        value={settings.outputVolume}
        focus={focus && !deafened}
        disabled={deafened}
        onChange={(outputVolume) => settings.patch({ outputVolume })}
      />
      <Volume
        id={`${ids}-stream`}
        label={t("output.liveSound")}
        value={settings.sourceAudioVolume}
        disabled={deafened || muted}
        onChange={(sourceAudioVolume) => settings.patch({ sourceAudioVolume })}
        action={
          <button
            type="button"
            aria-pressed={muted}
            aria-label={t("output.muteLiveSound")}
            title={
              muted ? t("quick.unmuteLiveSound") : t("output.muteLiveSound")
            }
            className={`voice-control voice-control-compact${muted ? " is-off" : ""}`}
            onClick={() => settings.patch({ sourceAudioMuted: !muted })}
          >
            {muted ? <SpeakerOffIcon size={16} /> : <SpeakerIcon size={16} />}
          </button>
        }
      />
      {deafened ? (
        <p className="voice-quick-note">{t("quick.deafened")}</p>
      ) : null}
    </div>
  );
}

export function QuickCallSettings({ onMore }: { onMore: () => void }) {
  const t = useT(voiceSettings);
  const ids = useId();
  const settings = useMediaSettings();
  const openSettings = useOpenMediaSettings();
  const capable = useCapabilities();
  const joined = useVoice((s) => s.status === "joined");
  const micLive = useVoice((s) => s.mic === "live" || s.mic === "ptt-idle");
  const { devices, loaded, reveal } = useMediaDevices();
  const microphone = deviceChoices(devices.audioinput, settings.audioInputId);
  const speaker = deviceChoices(devices.audiooutput, settings.audioOutputId);
  const camera = deviceChoices(devices.videoinput, settings.videoInputId);
  const [denied, setDenied] = useState(false);
  return (
    <div className="voice-quick">
      <div className="voice-quick-field">
        <label htmlFor={`${ids}-mic`}>{t("input.microphone")}</label>
        <Select
          id={`${ids}-mic`}
          value={microphone.value}
          onChange={(event) =>
            settings.patch({ audioInputId: event.target.value })
          }
        >
          {microphone.options.map((option) => (
            <option key={option.id} value={option.id}>
              {option.label}
            </option>
          ))}
        </Select>
        <NoOtherMicrophone devices={devices.audioinput} loaded={loaded} />
        {joined && micLive ? <SendLevel /> : null}
        {loaded && needsDeviceLabels(devices.audioinput) ? (
          <div className="voice-quick-reveal">
            <span>
              {denied ? t("quick.micDenied") : t("quick.namesAfterPermission")}
            </span>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => void reveal("audio").then((ok) => setDenied(!ok))}
            >
              {t("devices.revealMic")}
            </Button>
          </div>
        ) : null}
      </div>
      {canChooseSpeaker() ? (
        <div className="voice-quick-field">
          <label htmlFor={`${ids}-speaker`}>{t("output.speaker")}</label>
          <Select
            id={`${ids}-speaker`}
            value={speaker.value}
            onChange={(event) =>
              settings.patch({ audioOutputId: event.target.value })
            }
          >
            {speaker.options.map((option) => (
              <option key={option.id} value={option.id}>
                {option.label}
              </option>
            ))}
          </Select>
        </div>
      ) : null}
      {capable.camera ? (
        <div className="voice-quick-field">
          <label htmlFor={`${ids}-camera`}>{t("camera.title")}</label>
          <Select
            id={`${ids}-camera`}
            value={camera.value}
            onChange={(event) =>
              settings.patch({ videoInputId: event.target.value })
            }
          >
            {camera.options.map((option) => (
              <option key={option.id} value={option.id}>
                {option.label}
              </option>
            ))}
          </Select>
          {loaded && needsDeviceLabels(devices.videoinput) ? (
            <Button
              size="sm"
              variant="ghost"
              className="voice-quick-camera-names"
              onClick={() => void reveal("video")}
            >
              {t("devices.revealCamera")}
            </Button>
          ) : null}
        </div>
      ) : null}
      <Volume
        id={`${ids}-voices`}
        label={t("output.calls")}
        value={settings.outputVolume}
        onChange={(outputVolume) => settings.patch({ outputVolume })}
      />
      <Volume
        id={`${ids}-stream`}
        label={t("output.liveSound")}
        value={settings.sourceAudioVolume}
        disabled={settings.sourceAudioMuted}
        onChange={(sourceAudioVolume) => settings.patch({ sourceAudioVolume })}
      />
      <InputModeChoice />
      <Button
        size="sm"
        variant="ghost"
        className="voice-quick-more"
        onClick={() => {
          onMore();
          openSettings("audio");
        }}
      >
        {t("quick.allSettings")}
      </Button>
    </div>
  );
}

/** How the microphone opens: voice activity or push-to-talk. Where the
 * call's server allows no voice activity it shows push-to-talk and says why;
 * the user's choice stays for the servers that do (GEL-84). */
function InputModeChoice() {
  const t = useT(voiceSettings);
  const pttKey = useMediaSettings((s) => pushToTalkBinding(s.shortcuts));
  const patch = useMediaSettings((s) => s.patch);
  const policy = useVoicePolicy();
  return (
    <>
      <ChipGroup<VoiceInputMode>
        label={t("ptt.modeLabel")}
        className="voice-quick-mode"
        options={[
          {
            value: "activity",
            label: t("ptt.activity"),
            disabled: !policy.voiceActivity,
          },
          { value: "ptt", label: t("ptt.ptt") },
        ]}
        value={policy.input}
        onChange={(voiceInput) => {
          if (policy.voiceActivity) patch({ voiceInput });
        }}
      />
      {!policy.voiceActivity ? (
        <p className="voice-quick-note">{t("ptt.onlyHere")}</p>
      ) : null}
      {policy.input === "ptt" && !pttKey ? (
        <p className="voice-quick-note">{t("quick.noKey")}</p>
      ) : null}
    </>
  );
}

/** The microphone's arrow in the call bar: the microphone with what the
 * others hear of it, its gain, how it opens, the noise filter and its
 * test, in the order of Settings → Audio. */
export function MicrophoneSettings({
  focusField = true,
  onMore,
  onTest,
}: {
  /** Opened from the keyboard: the microphone's select takes the focus
   * (and shows its ring); else the panel does. */
  focusField?: boolean;
  onMore: () => void;
  /** "Mikrofon testen": the popover closes for the test's dialog. */
  onTest: () => void;
}) {
  const t = useT(voiceSettings);
  const ids = useId();
  const settings = useMediaSettings();
  const openSettings = useOpenMediaSettings();
  const micLive = useVoice((s) => s.mic === "live" || s.mic === "ptt-idle");
  const silent = useSilentMic((s) => s.silent);
  const { devices, loaded, reveal } = useMediaDevices();
  const microphone = deviceChoices(devices.audioinput, settings.audioInputId);
  const [denied, setDenied] = useState(false);
  const gain = Math.round(settings.inputGain * 100);
  return (
    <div
      className="voice-quick"
      tabIndex={-1}
      {...dialogFocusWhen(!focusField)}
    >
      <div className="voice-quick-field">
        <label htmlFor={`${ids}-mic`}>{t("input.microphone")}</label>
        <Select
          id={`${ids}-mic`}
          {...dialogFocusWhen(focusField)}
          value={microphone.value}
          aria-describedby={silent ? `${ids}-silent` : undefined}
          onChange={(event) =>
            settings.patch({ audioInputId: event.target.value })
          }
        >
          {microphone.options.map((option) => (
            <option key={option.id} value={option.id}>
              {option.label}
            </option>
          ))}
        </Select>
        {/* Opened from the notice: the device that sends nothing. */}
        {silent ? (
          <p id={`${ids}-silent`} className="voice-quick-warning">
            <WarningIcon size={14} />
            <span>{t("quick.noSignal")}</span>
          </p>
        ) : null}
        <NoOtherMicrophone devices={devices.audioinput} loaded={loaded} />
        {loaded && needsDeviceLabels(devices.audioinput) ? (
          <div className="voice-quick-reveal">
            <span>
              {denied ? t("quick.micDenied") : t("quick.namesAfterPermission")}
            </span>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => void reveal("audio").then((ok) => setDenied(!ok))}
            >
              {t("devices.revealMic")}
            </Button>
          </div>
        ) : null}
      </div>
      {micLive ? (
        <div className="voice-quick-field">
          <span id={`${ids}-level`} className="voice-quick-caption">
            {t("quick.sendLevel")}
          </span>
          <SendLevel labelledBy={`${ids}-level`} />
        </div>
      ) : null}
      <div className="voice-quick-volume">
        <label htmlFor={`${ids}-gain`}>{t("input.gain")}</label>
        <output htmlFor={`${ids}-gain`}>
          {t("percent", { percent: gain })}
        </output>
        <input
          id={`${ids}-gain`}
          type="range"
          min={0}
          max={200}
          value={gain}
          aria-valuetext={t("percent", { percent: gain })}
          style={{ "--lr-range-value": `${gain / 2}%` } as CSSProperties}
          onChange={(event) =>
            settings.patch({ inputGain: Number(event.target.value) / 100 })
          }
          className="lr-range"
        />
      </div>
      <div className="voice-quick-field">
        <span className="voice-quick-caption" aria-hidden="true">
          {t("ptt.modeLabel")}
        </span>
        <InputModeChoice />
      </div>
      <NoiseFilterField id={`${ids}-filter`} />
      <div className="voice-quick-links">
        <Button
          size="sm"
          variant="ghost"
          className="voice-quick-more"
          onClick={onTest}
        >
          {t("input.testMicrophone")}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          className="voice-quick-more"
          onClick={() => {
            onMore();
            openSettings("audio");
          }}
        >
          {t("quick.allSettings")}
        </Button>
      </div>
    </div>
  );
}

/** The headset's arrow in the call bar: the speaker where the browser lets
 * Gelabber choose it, and the call's volumes as the bar's other popovers
 * show them (CallSound: off while deafened, with the Live sound's mute). */
export function OutputSettings({
  focusField = true,
  onMore,
}: {
  /** Opened from the keyboard: the first field takes the focus. */
  focusField?: boolean;
  onMore: () => void;
}) {
  const t = useT(voiceSettings);
  const ids = useId();
  const settings = useMediaSettings();
  const openSettings = useOpenMediaSettings();
  const { devices } = useMediaDevices();
  const speaker = deviceChoices(devices.audiooutput, settings.audioOutputId);
  const chooseSpeaker = canChooseSpeaker();
  return (
    <div
      className="voice-quick"
      tabIndex={-1}
      {...dialogFocusWhen(!focusField)}
    >
      {chooseSpeaker ? (
        <div className="voice-quick-field">
          <label htmlFor={`${ids}-speaker`}>{t("output.speaker")}</label>
          <Select
            id={`${ids}-speaker`}
            {...dialogFocusWhen(focusField)}
            value={speaker.value}
            onChange={(event) =>
              settings.patch({ audioOutputId: event.target.value })
            }
          >
            {speaker.options.map((option) => (
              <option key={option.id} value={option.id}>
                {option.label}
              </option>
            ))}
          </Select>
        </div>
      ) : null}
      <CallSound focus={focusField && !chooseSpeaker} />
      <Button
        size="sm"
        variant="ghost"
        className="voice-quick-more"
        onClick={() => {
          onMore();
          openSettings("audio");
        }}
      >
        {t("quick.allSettings")}
      </Button>
    </div>
  );
}

/** Under the microphone's select when the browser lists no other one
 * (GEL-515): the select alone does not say that nothing else was found.
 * Not while the browser still hides the names (it may list one then). */
function NoOtherMicrophone({
  devices,
  loaded,
}: {
  devices: Parameters<typeof onlyDevice>[0];
  loaded: boolean;
}) {
  const t = useT(voiceSettings);
  if (!loaded || needsDeviceLabels(devices) || !onlyDevice(devices))
    return null;
  return <p className="voice-quick-note">{t("quick.noOtherMic")}</p>;
}

type VoiceSettingsKey = keyof typeof voiceSettings.de;

/** What runs under the noise filter's select: the chosen filter's short
 * hint while it runs; otherwise the line of the settings page. While a new
 * choice takes over, that it loads. Nothing without a capture. A filter
 * that fell back says so in NoiseFilterFallback instead. */
function noiseFilterStatus(
  chosen: AudioProcessingMode,
  processing: Pick<ProcessingInfo, "requested" | "actual" | "message">,
  t: (key: VoiceSettingsKey) => string,
  loading: string,
): string | null {
  if (processing.actual === null) return null;
  if (processing.requested !== chosen) return loading;
  if (processing.actual !== chosen) return processing.message;
  return t(FILTER_HINTS[chosen]);
}

const FILTER_HINTS = {
  enhanced: "quick.filterHint.enhanced",
  strong: "quick.filterHint.strong",
  browser: "quick.filterHint.browser",
  original: "quick.filterHint.original",
} as const satisfies Record<AudioProcessingMode, VoiceSettingsKey>;

/** The noise filter in a call, with its status line (noiseFilterStatus). */
function NoiseFilterField({ id }: { id: string }) {
  const t = useT(voiceSettings);
  const tc = useT(common);
  const chosen = useMediaSettings((s) => s.processingMode);
  const patch = useMediaSettings((s) => s.patch);
  const processing = useAudioProcessing();
  const mismatch = filterMismatch(chosen, processing);
  const status = mismatch
    ? null
    : noiseFilterStatus(chosen, processing, t, tc("loading"));
  return (
    <div className="voice-quick-field">
      <label htmlFor={id}>{t("quick.noiseFilter")}</label>
      <Select
        id={id}
        value={chosen}
        aria-describedby={status || mismatch ? `${id}-status` : undefined}
        onChange={(event) =>
          patch({ processingMode: asProcessingMode(event.target.value) })
        }
      >
        {(Object.keys(AUDIO_PROCESSING) as AudioProcessingMode[]).map(
          (mode) => (
            <option key={mode} value={mode}>
              {t(AUDIO_PROCESSING[mode].label)}
            </option>
          ),
        )}
      </Select>
      {mismatch ? (
        <NoiseFilterFallback
          id={`${id}-status`}
          className="voice-quick-note"
          chosen={chosen}
          mismatch={mismatch}
        />
      ) : status ? (
        <p id={`${id}-status`} role="status" className="voice-quick-note">
          {status}
        </p>
      ) : null}
    </div>
  );
}

function Volume({
  id,
  label,
  value,
  disabled = false,
  focus = false,
  onChange,
  action,
}: {
  id: string;
  label: string;
  value: number;
  disabled?: boolean;
  /** Focus starts here when the popover opens. */
  focus?: boolean;
  onChange: (value: number) => void;
  /** A button after the percentage, such as the volume's mute. */
  action?: ReactNode;
}) {
  const t = useT(voiceSettings);
  const percent = t("percent", { percent: Math.round(value * 100) });
  return (
    <div className={`voice-quick-volume${action ? " has-action" : ""}`}>
      <label htmlFor={id}>{label}</label>
      <output htmlFor={id}>{percent}</output>
      {action}
      <input
        id={id}
        type="range"
        {...dialogInitialFocus(focus)}
        min={0}
        max={PLAYBACK_SLIDER_MAX}
        value={playbackSliderPosition(value)}
        aria-valuetext={percent}
        disabled={disabled}
        style={
          {
            "--lr-range-value": playbackSliderFill(value),
          } as CSSProperties
        }
        onChange={(event) =>
          onChange(playbackSliderVolume(Number(event.target.value)))
        }
        className="lr-range"
      />
    </div>
  );
}

const TRACK_CHECK_MS = 1_000;

function sendTrack(): MediaStreamTrack | null {
  const track = voiceMicrophones().sender?.track;
  return track && track.readyState !== "ended" ? track : null;
}

/** What the call sends right now, from a copy of the microphone track the
 * call holds: no second capture, which a phone would take the first one
 * away for. */
function SendLevel({ labelledBy }: { labelledBy?: string }) {
  const t = useT(voiceSettings);
  const [level, setLevel] = useState(0);
  const [track, setTrack] = useState(sendTrack);
  // Another microphone chosen here replaces the call's track a moment
  // later; the copy follows, so the old device is let go.
  useEffect(() => {
    const timer = setInterval(() => setTrack(sendTrack()), TRACK_CHECK_MS);
    return () => clearInterval(timer);
  }, []);
  useEffect(() => {
    if (!track) return;
    const { copy, level: sent } = sentLevelMeter(track);
    const meter = createMicrophoneSession(
      { onState: () => {}, onLevel: (value) => setLevel(sent(value)) },
      {
        mediaDevices: {
          getUserMedia: async () => new MediaStream([copy]),
        },
        AudioContextClass: window.AudioContext,
        requestFrame: window.requestAnimationFrame.bind(window),
        cancelFrame: window.cancelAnimationFrame.bind(window),
      },
    );
    void meter.start();
    return () => {
      meter.stop();
      copy.stop();
    };
  }, [track]);
  return (
    <meter
      className="voice-quick-level"
      min={0}
      max={100}
      low={8}
      value={track ? level : 0}
      aria-label={labelledBy ? undefined : t("quick.sendLevel")}
      aria-labelledby={labelledBy}
    />
  );
}
