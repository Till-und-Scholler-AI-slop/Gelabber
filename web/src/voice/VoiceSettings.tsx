import {
  filterMismatch,
  retryNoiseFilter,
  useAudioProcessing,
} from "./audioProcessing.ts";
import { NoiseFilterFallback } from "./NoiseFilterFallback.tsx";
import { InputSensitivity } from "./InputSensitivity.tsx";
import {
  BackgroundError,
  backgroundSupported,
  useBackgroundProblem,
} from "./background.ts";
import {
  canChooseSpeaker,
  canPlaceVoices,
  useCapabilities,
} from "./capabilities.ts";
import { CameraPicture } from "./CameraPreview.tsx";
import { useCameraPreview } from "./cameraPreview.ts";
import { MicrophoneTest } from "./MicrophoneTest.tsx";
import { PushToTalkSettings } from "./PushToTalkSettings.tsx";
import { Troubleshooting } from "./Troubleshooting.tsx";
import {
  deviceChoices,
  needsDeviceLabels,
  useMediaDevices,
} from "./devices.ts";
// Shared Voice/Video form. Used on /settings and in-call.

import { useState, type ReactNode } from "react";
import { useT, type TFunction } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { formatNumber } from "../i18n/format.ts";
import { Button } from "../components/ui/Button.tsx";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { Input } from "../components/ui/Input.tsx";
import { RadioCard } from "../components/ui/RadioCard.tsx";
import { Select as UiSelect } from "../components/ui/Select.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import "./quality.css";
import { CallSoundSettings } from "./CallSoundSettings.tsx";
import { useVoice } from "./voiceStore.ts";
import {
  SettingRow,
  SettingsGroup,
  Slider,
  SwitchLine,
} from "./settingsLayout.tsx";

import {
  AUDIO_PROCESSING,
  AUDIO_QUALITY,
  audioBitrate,
  type AudioProcessingMode,
  asCameraBackground,
  CAMERA_BACKGROUNDS,
  type DeviceOption,
  DUCKING_STRENGTHS,
  type DuckingStrength,
  type StreamApply,
  type StreamKind,
  type StreamProfileId,
  STREAM_PROFILES,
  VIDEO_RESOLUTIONS,
  VIDEO_FRAME_RATES,
  VIDEO_SEND_BUDGET,
  explicitStreamProfile,
  isLocalFilter,
  type VideoResolution,
  type VideoFrameRate,
  formatVideoBitrate,
  MAX_PLAYBACK_VOLUME,
  PLAYBACK_SLIDER_MAX,
  playbackSliderPosition,
  playbackSliderVolume,
  sharesSourceAudio,
  sourceAudioChoice,
  uploadLimitFromField,
  VIDEO_UPLOAD_LIMIT_MBIT,
  useMediaSettings,
  videoSendBudget,
} from "./settings.ts";

type T = TFunction<typeof voiceSettings.de>;

/** 100 % sits in the middle of a playback slider. */
const playbackScale = (t: T) =>
  [
    t("percent", { percent: 0 }),
    t("percent", { percent: 100 }),
    t("percent", { percent: MAX_PLAYBACK_VOLUME * 100 }),
  ] as const;

type SettingsSection = "all" | "audio" | "video";

export function MediaSettingsForm({
  section = "all",
}: {
  section?: SettingsSection;
}) {
  const t = useT(voiceSettings);
  const tc = useT(common);
  const percent = (value: number) => t("percent", { percent: value });
  const showAudio = section === "all" || section === "audio";
  const showVideo = section === "all" || section === "video";
  const settings = useMediaSettings();
  const processing = useAudioProcessing();
  const audioLimit = audioBitrate(settings);
  const videoLimit = videoSendBudget(settings);
  const [microphoneTest, setMicrophoneTest] = useState(false);
  const { devices, loaded, reveal } = useMediaDevices();
  const [revealFailed, setRevealFailed] = useState(false);
  const [cameraRevealFailed, setCameraRevealFailed] = useState(false);
  const chooseSpeaker = canChooseSpeaker();
  const placeVoices = canPlaceVoices(settings.audioOutputId);
  const capable = useCapabilities();
  const processingModes = AUDIO_PROCESSING;
  const mismatch = filterMismatch(settings.processingMode, processing);
  // Opening the page asks for nothing: the picture comes by itself once the
  // browser names the cameras, so after "Kameranamen anzeigen" at the latest.
  const cameraOn = useVoice((s) => s.localCamera !== null);
  const showsPreview =
    showVideo &&
    (cameraOn ||
      (capable.camera && loaded && !needsDeviceLabels(devices.videoinput)));
  const cameraPreview = useCameraPreview(showsPreview);
  // A preview that failed says it already.
  const backgroundProblem = useBackgroundProblem(({ effect, reason }) =>
    effect === settings.cameraBackground &&
    cameraPreview.preview.phase !== "failed"
      ? new BackgroundError(reason).message
      : null,
  );

  return (
    <div className="media-settings-form text-left">
      {section === "all" && (
        <p className="text-sm text-lr-muted">{t("form.intro")}</p>
      )}

      {showAudio && (
        <SettingsGroup title={t("input.title")}>
          <SettingRow label={t("input.microphone")} htmlFor="audio-input">
            <DeviceSelect
              id="audio-input"
              devices={devices.audioinput}
              value={settings.audioInputId}
              onChange={(value) => settings.patch({ audioInputId: value })}
            />
            {loaded && needsDeviceLabels(devices.audioinput) && (
              <div className="media-settings-reveal">
                <p className="text-xs text-lr-muted">
                  {revealFailed
                    ? t("devices.revealMicFailed")
                    : t("devices.revealMicHint")}
                </p>
                <Button
                  size="sm"
                  onClick={() =>
                    void reveal("audio").then((ok) => setRevealFailed(!ok))
                  }
                >
                  {t("devices.revealMic")}
                </Button>
              </div>
            )}
            {/* Next to the microphone, in view when the dialog opens. */}
            <div className="media-actions">
              <Button size="sm" onClick={() => setMicrophoneTest(true)}>
                {t("input.testMicrophone")}
              </Button>
            </div>
          </SettingRow>
          <SettingRow label={t("input.gain")} htmlFor="input-gain">
            <Slider
              id="input-gain"
              min={0}
              max={200}
              value={Math.round(settings.inputGain * 100)}
              suffix={percent(Math.round(settings.inputGain * 100))}
              scale={[percent(0), percent(100), percent(200)]}
              onChange={(value) => settings.patch({ inputGain: value / 100 })}
              hint={t("input.gainHint")}
            />
          </SettingRow>
          <PushToTalkSettings />
          <InputSensitivity />
          <SettingRow label={t("input.filter")}>
            <div className="media-cards">
              {(Object.keys(processingModes) as AudioProcessingMode[]).map(
                (mode) => (
                  <RadioCard
                    key={mode}
                    name="audio-processing"
                    label={t(processingModes[mode].label)}
                    description={t(processingModes[mode].hint)}
                    checked={settings.processingMode === mode}
                    onChange={() => settings.patch({ processingMode: mode })}
                    // Standard or Strong clicked again after it fell back:
                    // try again.
                    onClick={() => {
                      if (
                        isLocalFilter(mode) &&
                        settings.processingMode === mode
                      )
                        retryNoiseFilter();
                    }}
                  />
                ),
              )}
            </div>
            {mismatch ? (
              <NoiseFilterFallback
                className="media-hint"
                chosen={settings.processingMode}
                mismatch={mismatch}
              />
            ) : (
              <p role="status" className="media-hint">
                {processing.message}
              </p>
            )}
          </SettingRow>
        </SettingsGroup>
      )}
      {showAudio && (
        <SettingsGroup title={t("output.title")}>
          {chooseSpeaker ? (
            <SettingRow label={t("output.speaker")} htmlFor="audio-output">
              <DeviceSelect
                id="audio-output"
                devices={devices.audiooutput}
                value={settings.audioOutputId}
                onChange={(value) => settings.patch({ audioOutputId: value })}
              />
            </SettingRow>
          ) : (
            <SettingRow label={t("output.speaker")}>
              <p className="media-hint media-row-text">
                {t("output.speakerUnsupported")}
              </p>
            </SettingRow>
          )}
          <SettingRow label={t("output.calls")} htmlFor="output-volume">
            <Slider
              id="output-volume"
              min={0}
              max={PLAYBACK_SLIDER_MAX}
              value={playbackSliderPosition(settings.outputVolume)}
              suffix={percent(Math.round(settings.outputVolume * 100))}
              scale={playbackScale(t)}
              onChange={(value) =>
                settings.patch({ outputVolume: playbackSliderVolume(value) })
              }
              hint={t("output.callsHint")}
            />
          </SettingRow>
          <SettingRow
            label={t("output.liveSound")}
            htmlFor="source-audio-volume"
          >
            <Slider
              id="source-audio-volume"
              min={0}
              max={PLAYBACK_SLIDER_MAX}
              value={playbackSliderPosition(settings.sourceAudioVolume)}
              suffix={percent(Math.round(settings.sourceAudioVolume * 100))}
              scale={playbackScale(t)}
              disabled={settings.sourceAudioMuted}
              onChange={(value) =>
                settings.patch({
                  sourceAudioVolume: playbackSliderVolume(value),
                })
              }
              hint={t("output.liveSoundHint")}
            />
            <Toggle
              id="source-audio-muted"
              label={t("output.muteLiveSound")}
              checked={settings.sourceAudioMuted}
              onChange={(sourceAudioMuted) =>
                settings.patch({ sourceAudioMuted })
              }
            />
          </SettingRow>
          <SettingRow label={t("output.ducking")} htmlFor="live-ducking">
            <SwitchLine
              id="live-ducking"
              checked={settings.liveDucking}
              onChange={(liveDucking) => settings.patch({ liveDucking })}
            >
              {t("output.duckingHint")}
            </SwitchLine>
            <ChipGroup<DuckingStrength>
              label={t("output.duckingStrength")}
              options={DUCKING_STRENGTHS.map((value) => ({
                value,
                label: t(`output.ducking.${value}`),
                disabled: !settings.liveDucking,
              }))}
              value={settings.liveDuckingStrength}
              onChange={(liveDuckingStrength) =>
                settings.patch({ liveDuckingStrength })
              }
            />
            <Toggle
              id="live-ducking-own"
              label={t("output.duckingOwn")}
              checked={settings.liveDuckingOwn}
              disabled={!settings.liveDucking}
              onChange={(liveDuckingOwn) => settings.patch({ liveDuckingOwn })}
            />
          </SettingRow>
          <SettingRow label={t("output.spatial")} htmlFor="spatial-audio">
            <SwitchLine
              id="spatial-audio"
              checked={settings.spatialAudio}
              disabled={!placeVoices}
              onChange={(spatialAudio) => settings.patch({ spatialAudio })}
            >
              {placeVoices
                ? t("output.spatialHint")
                : t("output.spatialUnsupported")}
            </SwitchLine>
          </SettingRow>
          <SettingRow label={t("output.liveFloat")} htmlFor="live-float">
            <SwitchLine
              id="live-float"
              checked={settings.liveFloat}
              onChange={(liveFloat) => settings.patch({ liveFloat })}
            >
              {t("output.liveFloatHint")}
            </SwitchLine>
          </SettingRow>
          <CallSoundSettings />
        </SettingsGroup>
      )}
      {showAudio && (
        <AdvancedAudio expanded={section === "all"} title={t("advanced.title")}>
          <SettingRow label={t("advanced.echo")} htmlFor="aec">
            <SwitchLine
              id="aec"
              checked={settings.echoCancellation}
              onChange={(echoCancellation) =>
                settings.patch({ echoCancellation })
              }
            >
              {t("advanced.echoHint")}
            </SwitchLine>
          </SettingRow>
          {settings.processingMode === "browser" && (
            <SettingRow label={t("advanced.noise")} htmlFor="ns">
              <SwitchLine
                id="ns"
                checked={settings.noiseSuppression}
                onChange={(noiseSuppression) =>
                  settings.patch({ noiseSuppression })
                }
              >
                {t("advanced.noiseHint")}
              </SwitchLine>
            </SettingRow>
          )}
          {settings.processingMode !== "original" && (
            <SettingRow label={t("advanced.autoGain")} htmlFor="agc">
              <SwitchLine
                id="agc"
                checked={settings.autoGainControl}
                onChange={(autoGainControl) =>
                  settings.patch({ autoGainControl })
                }
              >
                {t("advanced.autoGainHint")}
              </SwitchLine>
            </SettingRow>
          )}
        </AdvancedAudio>
      )}

      {showVideo && (
        <SettingsGroup
          title={t("camera.title")}
          badge={profileSummary(t, settings.cameraProfile)}
        >
          <SettingRow label={t("camera.device")} htmlFor="video-input">
            <DeviceSelect
              id="video-input"
              devices={devices.videoinput}
              value={settings.videoInputId}
              onChange={(value) => settings.patch({ videoInputId: value })}
            />
            {loaded && needsDeviceLabels(devices.videoinput) && (
              <div className="media-settings-reveal">
                <p className="text-xs text-lr-muted">
                  {cameraRevealFailed
                    ? t("devices.revealCameraFailed")
                    : t("devices.revealCameraHint")}
                </p>
                <Button
                  size="sm"
                  onClick={() =>
                    void reveal("video").then((ok) =>
                      setCameraRevealFailed(!ok),
                    )
                  }
                >
                  {t("devices.revealCamera")}
                </Button>
              </div>
            )}
          </SettingRow>
          {backgroundSupported() || settings.cameraBackground !== "off" ? (
            <SettingRow
              label={t("camera.background")}
              htmlFor="camera-background"
            >
              <Select
                id="camera-background"
                value={settings.cameraBackground}
                onChange={(id) =>
                  settings.patch({ cameraBackground: asCameraBackground(id) })
                }
                options={CAMERA_BACKGROUNDS.map((id) => ({
                  id,
                  label: t(`camera.background.${id}`),
                }))}
              />
              {settings.cameraBackground === "off" ? null : (
                <p
                  className="media-hint"
                  role={backgroundProblem ? "status" : undefined}
                >
                  {backgroundProblem ?? t("camera.backgroundHint")}
                </p>
              )}
            </SettingRow>
          ) : null}
          {showsPreview ? (
            <SettingRow label={t("camera.preview")}>
              <CameraPicture preview={cameraPreview.preview} />
              {cameraPreview.preview.phase === "failed" ? (
                <Button
                  size="sm"
                  className="self-start"
                  onClick={cameraPreview.retry}
                >
                  {tc("tryAgain")}
                </Button>
              ) : (
                <p className="media-hint">{t("camera.previewHint")}</p>
              )}
            </SettingRow>
          ) : null}
          <SettingRow label={t("camera.askFirst")} htmlFor="camera-preview">
            <SwitchLine
              id="camera-preview"
              checked={settings.cameraPreview}
              onChange={(cameraPreview) => settings.patch({ cameraPreview })}
            >
              {t("camera.askFirstHint")}
            </SwitchLine>
          </SettingRow>
          <SettingRow label={t("quality.label")}>
            <StreamProfileFields
              kind="camera"
              name="camera-stream-profile"
              value={settings.cameraProfile}
              apply={settings.cameraProfileApply}
              onChange={(cameraProfile) => settings.patch({ cameraProfile })}
            />
          </SettingRow>
        </SettingsGroup>
      )}
      {showVideo && (
        <SettingsGroup
          title={t("live.title")}
          badge={profileSummary(t, settings.screenProfile)}
        >
          <SettingRow label={t("quality.label")}>
            <StreamProfileFields
              kind="screen"
              name="screen-stream-profile"
              value={settings.screenProfile}
              apply={settings.screenProfileApply}
              onChange={(screenProfile) => settings.patch({ screenProfile })}
            />
            <p className="media-hint">{t("live.qualityHint")}</p>
          </SettingRow>
          {/* The same switch sits in the Live menu of the call controls. */}
          <SettingRow label={t("live.keepSharp")} htmlFor="screen-keep-sharp">
            <SwitchLine
              id="screen-keep-sharp"
              checked={settings.screenMode === "sharp"}
              onChange={(on) =>
                settings.patch({ screenMode: on ? "sharp" : "smooth" })
              }
            >
              {settings.screenMode === "sharp"
                ? t("live.keepSharpOn")
                : t("live.keepSharpOff")}
            </SwitchLine>
          </SettingRow>
          {/* Only where a Live can carry sound; the same switch sits in
              the Live menu of the call controls. */}
          {capable.appAudio && (
            <section
              className="stream-source-audio"
              aria-label={t("live.soundLabel")}
            >
              <SettingRow
                label={t("live.shareSound")}
                htmlFor="share-source-audio"
              >
                <SwitchLine
                  id="share-source-audio"
                  checked={sharesSourceAudio(settings)}
                  onChange={(on) =>
                    settings.patch({ sourceAudioShare: sourceAudioChoice(on) })
                  }
                >
                  {t("live.shareSoundHint")}
                </SwitchLine>
              </SettingRow>
            </section>
          )}
        </SettingsGroup>
      )}
      {showVideo && (
        <SettingsGroup
          title={t("upload.title")}
          badge={
            videoLimit
              ? formatVideoBitrate(videoLimit)
              : t("upload.noLimitBadge")
          }
        >
          <SettingRow label={t("upload.economy")} htmlFor="economy-mode">
            <SwitchLine
              id="economy-mode"
              checked={settings.economyMode}
              onChange={(economyMode) =>
                settings.patch({ economyMode, quality: "normal" })
              }
            >
              {settings.economyMode
                ? t("upload.economyOn", {
                    voice: audioLimit! / 1000,
                    video: formatVideoBitrate(videoLimit!),
                  })
                : t("upload.economyOff", {
                    voice: AUDIO_QUALITY.normal.bitrate / 1000,
                    video: formatVideoBitrate(VIDEO_SEND_BUDGET),
                  })}
            </SwitchLine>
          </SettingRow>
          <SettingRow label={t("upload.videoLimit")}>
            <div className="stream-upload-mode">
              <label>
                <input
                  type="radio"
                  className="ui-check"
                  name="video-upload-mode"
                  checked={settings.videoUploadLimit === 0}
                  onChange={() => settings.patch({ videoUploadLimit: 0 })}
                />{" "}
                {settings.economyMode
                  ? t("upload.economyLimit", {
                      limit: formatVideoBitrate(VIDEO_SEND_BUDGET),
                    })
                  : t("upload.noLimit")}
              </label>
              <label>
                <input
                  type="radio"
                  className="ui-check"
                  name="video-upload-mode"
                  checked={settings.videoUploadLimit > 0}
                  onChange={() =>
                    settings.patch({ videoUploadLimit: 10_000_000 })
                  }
                />{" "}
                {t("upload.customLimit")}
              </label>
            </div>
            {settings.videoUploadLimit > 0 && (
              <UploadLimitField
                limit={settings.videoUploadLimit}
                onLimit={(videoUploadLimit) =>
                  settings.patch({ videoUploadLimit })
                }
              />
            )}
            <p className="media-hint">{t("upload.limitHint")}</p>
          </SettingRow>
        </SettingsGroup>
      )}
      {showVideo && (
        <p className="stream-quality-budget">{t("form.applyNote")}</p>
      )}
      <Troubleshooting video={showVideo} />
      {microphoneTest && (
        <MicrophoneTest onClose={() => setMicrophoneTest(false)} />
      )}
    </div>
  );
}

/** The custom limit in Mbit/s. The text is its own while typing: a field
 * that holds no accepted limit (empty, "0" on the way to "0.5", out of
 * range) keeps the stored limit. Leaving it or pressing Enter then says so,
 * with the accepted range, until the field is typed in again (GEL-109). A
 * limit stored before the range keeps applying and is no error. */
function UploadLimitField({
  limit,
  onLimit,
}: {
  limit: number;
  onLimit: (limit: number) => void;
}) {
  const t = useT(voiceSettings);
  const [text, setText] = useState(String(limit / 1_000_000));
  const [shown, setShown] = useState(limit);
  const [checked, setChecked] = useState(false);
  if (shown !== limit) {
    setShown(limit);
    // The field's own text stays while it is the stored limit.
    if (uploadLimitFromField(text) !== limit)
      setText(String(limit / 1_000_000));
  }
  // The stored limit is no error, also one stored before the range.
  const accepted =
    text === String(limit / 1_000_000) || uploadLimitFromField(text) !== null;
  const error =
    checked && !accepted
      ? t("upload.customLimitError", {
          min: formatNumber(VIDEO_UPLOAD_LIMIT_MBIT.min, {
            useGrouping: false,
          }),
          max: formatNumber(VIDEO_UPLOAD_LIMIT_MBIT.max, {
            useGrouping: false,
          }),
          limit: formatVideoBitrate(limit),
        })
      : undefined;
  const id = "video-upload-limit";
  return (
    <div className="stream-upload-limit-field">
      <div className="stream-upload-limit">
        <Input
          id={id}
          type="number"
          min={VIDEO_UPLOAD_LIMIT_MBIT.min}
          max={VIDEO_UPLOAD_LIMIT_MBIT.max}
          step="any"
          aria-label={t("upload.customLimitLabel")}
          invalid={Boolean(error)}
          aria-describedby={error ? `${id}-error` : undefined}
          value={text}
          onChange={(event) => {
            setText(event.target.value);
            // Typing again: no error until the field is left again.
            setChecked(false);
            const next = uploadLimitFromField(event.target.value);
            if (next !== null) onLimit(next);
          }}
          onBlur={() => setChecked(true)}
          onKeyDown={(event) => {
            if (event.key === "Enter") setChecked(true);
          }}
        />
        <span>{t("upload.customLimitUnit")}</span>
      </div>
      {error && (
        <span id={`${id}-error`} className="ui-field-error" role="alert">
          {error}
        </span>
      )}
    </div>
  );
}

function AdvancedAudio({
  expanded,
  title,
  children,
}: {
  expanded: boolean;
  title: string;
  children: ReactNode;
}) {
  const t = useT(voiceSettings);
  if (expanded)
    return (
      <SettingsGroup title={title}>
        <div>{children}</div>
      </SettingsGroup>
    );
  return (
    <details className="media-disclosure">
      <summary>
        {title}
        <small>{t("advanced.subtitle")}</small>
      </summary>
      <div className="media-disclosure-body">{children}</div>
    </details>
  );
}

/** "Automatisch" or "1080p · 60 FPS", for a group's heading. */
function profileSummary(t: T, value: StreamProfileId): string {
  if (value === "balanced") return t("quality.auto");
  const { height, fps } = STREAM_PROFILES[value];
  return `${height === 2160 ? "4K" : `${height}p`} · ${fps} FPS`;
}

function StreamProfileFields({
  kind,
  name,
  value,
  apply,
  onChange,
}: {
  kind: StreamKind;
  name: string;
  value: StreamProfileId;
  apply: StreamApply;
  onChange: (value: StreamProfileId) => void;
}) {
  const t = useT(voiceSettings);
  const profile = STREAM_PROFILES[value];
  const automatic = value === "balanced";
  const height = (
    automatic && kind === "screen" ? 1080 : profile.height
  ) as VideoResolution;
  const fps = profile.fps as VideoFrameRate;
  return (
    <>
      <div className="stream-quality-fields">
        <Select
          id={`${name}-resolution`}
          label={t("quality.resolution")}
          value={automatic ? "auto" : String(height)}
          onChange={(next) =>
            onChange(
              next === "auto"
                ? "balanced"
                : explicitStreamProfile(Number(next) as VideoResolution, fps),
            )
          }
          options={[
            { id: "auto", label: t("quality.resolutionAuto") },
            ...VIDEO_RESOLUTIONS.map((resolution) => ({
              id: String(resolution),
              label: resolution === 2160 ? "4K · 2160p" : `${resolution}p`,
            })),
          ]}
        />
        <Select
          id={`${name}-fps`}
          label={t("quality.frameRate")}
          value={automatic ? "auto" : String(fps)}
          onChange={(next) =>
            onChange(
              next === "auto"
                ? "balanced"
                : explicitStreamProfile(height, Number(next) as VideoFrameRate),
            )
          }
          options={[
            ...(automatic
              ? [{ id: "auto", label: t("quality.frameRateAuto") }]
              : []),
            ...VIDEO_FRAME_RATES.map((rate) => ({
              id: String(rate),
              label: `${rate} FPS`,
            })),
          ]}
        />
      </div>
      <ApplyNote apply={apply} />
    </>
  );
}

function ApplyNote({ apply }: { apply: StreamApply }) {
  const t = useT(voiceSettings);
  if (apply === "live") {
    return <p className="media-hint">{t("quality.appliedLive")}</p>;
  }
  if (apply === "next") {
    return <p className="media-hint">{t("quality.appliesNext")}</p>;
  }
  return null;
}

/** A device field: the system's choice, then the devices the browser
 * lists (devices.ts). Its row names it. */
function DeviceSelect({
  id,
  devices,
  value,
  onChange,
}: {
  id: string;
  devices: DeviceOption[];
  value: string;
  onChange: (value: string) => void;
}) {
  const choices = deviceChoices(devices, value);
  return (
    <Select
      id={id}
      value={choices.value}
      onChange={onChange}
      options={choices.options}
    />
  );
}

function Select({
  id,
  label,
  value,
  onChange,
  options,
  defaultLabel = null,
}: {
  id: string;
  /** A small label above the field; without it, the row names the field. */
  label?: string;
  value: string;
  onChange: (value: string) => void;
  options: { id: string; label: string }[];
  /** An empty first entry, for "none chosen". */
  defaultLabel?: string | null;
}) {
  const field = (
    <UiSelect
      id={id}
      value={value}
      onChange={(event) => onChange(event.target.value)}
    >
      {defaultLabel !== null && <option value="">{defaultLabel}</option>}
      {options.map((option) => (
        <option key={option.id} value={option.id}>
          {option.label}
        </option>
      ))}
    </UiSelect>
  );
  if (!label) return field;
  return (
    <div className="media-field">
      <label htmlFor={id}>{label}</label>
      {field}
    </div>
  );
}

function Toggle({
  id,
  label,
  checked,
  onChange,
  disabled,
}: {
  id: string;
  label: string;
  checked: boolean;
  onChange: (value: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <Switch
      id={id}
      label={label}
      checked={checked}
      disabled={disabled}
      onChange={(event) => onChange(event.target.checked)}
    />
  );
}
