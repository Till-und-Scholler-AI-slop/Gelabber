// The quick call settings: devices, the noise filter, the two volumes and
// how the microphone opens, one tap away before a call (the voice page's
// gear) and in it (the arrows beside the call bar's microphone and
// headset, VoiceControls.tsx). Everything else stays in the full dialog,
// linked at the bottom. While a Live plays, the call bar adds a speaker
// with just the volumes.

import {
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";

import { dialogInitialFocus } from "../components/dialogFocus.ts";
import { GearIcon, SpeakerIcon, SpeakerOffIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { Select } from "../components/ui/Select.tsx";
import { useTooltip } from "../components/ui/Tooltip.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { useAudioProcessing, type ProcessingInfo } from "./audioProcessing.ts";
import type { CallSettingsTarget } from "./callBar.ts";
import { canChooseSpeaker, useCapabilities } from "./capabilities.ts";
import { useOpenMediaSettings } from "./mediaSettingsLink.ts";
import {
  deviceChoices,
  needsDeviceLabels,
  useMediaDevices,
} from "./devices.ts";
import { createMicrophoneSession, sentLevelMeter } from "./microphone.ts";
import type { VoiceInputMode } from "./pushToTalk.ts";
import { useVoice, voiceMicrophones } from "./session.ts";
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

/** The speaker in the call bar while someone's Live plays here: both
 * volumes and the stream's mute, without the rest of the settings. */
export function CallSoundButton({ className }: { className?: string }) {
  const t = useT(voiceSettings);
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const muted = useMediaSettings((s) => s.sourceAudioMuted);
  const tip = useTooltip({ label: t("quick.volume"), disabled: open });
  return (
    <>
      <IconButton
        {...tip.trigger}
        ref={anchor}
        label={t("quick.volume")}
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
        label={t("quick.volume")}
        placement="top-end"
        className="voice-quick-settings voice-quick-sound"
      >
        <CallSound />
      </Popover>
    </>
  );
}

export function CallSound() {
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

export function QuickCallSettings({
  onMore,
  focus = "microphone",
}: {
  onMore: () => void;
  /** Where focus starts: the microphone, or the speaker (the volume of the
   * calls where the browser chooses the speaker itself). */
  focus?: CallSettingsTarget;
}) {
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
  const chooseSpeaker = canChooseSpeaker();
  return (
    <div className="voice-quick">
      <div className="voice-quick-field">
        <label htmlFor={`${ids}-mic`}>{t("input.microphone")}</label>
        <Select
          id={`${ids}-mic`}
          {...dialogInitialFocus(focus === "microphone")}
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
      {/* In a call only, as the level: before one the popover hangs under
          its gear, where one more field would not fit a small window. */}
      {joined ? <NoiseFilterField id={`${ids}-filter`} /> : null}
      {chooseSpeaker ? (
        <div className="voice-quick-field">
          <label htmlFor={`${ids}-speaker`}>{t("output.speaker")}</label>
          <Select
            id={`${ids}-speaker`}
            {...dialogInitialFocus(focus === "speaker")}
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
        focus={focus === "speaker" && !chooseSpeaker}
        onChange={(outputVolume) => settings.patch({ outputVolume })}
      />
      <Volume
        id={`${ids}-stream`}
        label={t("output.liveSound")}
        value={settings.sourceAudioVolume}
        disabled={settings.sourceAudioMuted}
        onChange={(sourceAudioVolume) => settings.patch({ sourceAudioVolume })}
      />
      <ChipGroup<VoiceInputMode>
        label={t("ptt.modeLabel")}
        className="voice-quick-mode"
        options={[
          { value: "activity", label: t("ptt.activity") },
          { value: "ptt", label: t("ptt.ptt") },
        ]}
        value={settings.voiceInput}
        onChange={(voiceInput) => settings.patch({ voiceInput })}
      />
      {settings.voiceInput === "ptt" && !settings.pttKey ? (
        <p className="voice-quick-note">{t("quick.noKey")}</p>
      ) : null}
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

type VoiceSettingsKey = keyof typeof voiceSettings.de;

/** What runs under the noise filter's select: the chosen filter's short
 * hint while it runs; otherwise the line of the settings page, which says
 * why another one runs (Strong fell back to Standard). While a new choice
 * takes over, that it loads. Nothing without a capture. */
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
  const status = noiseFilterStatus(chosen, processing, t, tc("loading"));
  return (
    <div className="voice-quick-field">
      <label htmlFor={id}>{t("quick.noiseFilter")}</label>
      <Select
        id={id}
        value={chosen}
        aria-describedby={status ? `${id}-status` : undefined}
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
      {status ? (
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
function SendLevel() {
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
      aria-label={t("quick.sendLevel")}
    />
  );
}
