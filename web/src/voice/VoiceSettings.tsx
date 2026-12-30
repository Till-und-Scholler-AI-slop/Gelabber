// Settings › Ton & Video (GEL-919): the devices, then speaking, volume,
// video and Live; quality, further filters and troubleshooting fold.

import { useState, type ReactNode } from "react";

import {
  PageRow,
  SelectRow,
  SettingRow,
  SettingsFold,
  SettingsGroup,
  SliderRow,
  StripRow,
  SwitchRow,
} from "../components/SettingsRows.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useT } from "../i18n/catalog.ts";
import { settings as settingsTexts } from "../i18n/catalogs/settings.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { formatNumber } from "../i18n/format.ts";
import { useInstallation } from "../pwa/install.ts";
import {
  filterMismatch,
  retryNoiseFilter,
  useAudioProcessing,
} from "./audioProcessing.ts";
import {
  BackgroundError,
  backgroundSupported,
  useBackgroundProblem,
} from "./background.ts";
import { CameraTest } from "./CameraPreview.tsx";
import {
  canChooseSpeaker,
  canPlaceVoices,
  useCapabilities,
} from "./capabilities.ts";
import {
  deviceChoices,
  needsDeviceLabels,
  useMediaDevices,
} from "./devices.ts";
import { InputSensitivity } from "./InputSensitivity.tsx";
import { MicrophoneTest } from "./MicrophoneTest.tsx";
import { NoiseFilterFallback } from "./NoiseFilterFallback.tsx";
import { PushToTalkSettings } from "./PushToTalkSettings.tsx";
import "./quality.css";
import {
  AUDIO_PROCESSING,
  CAMERA_BACKGROUNDS,
  DUCKING_STRENGTHS,
  FILTER_STRIP,
  formatVideoBitrate,
  isLocalFilter,
  MAX_PLAYBACK_VOLUME,
  PLAYBACK_SLIDER_MAX,
  playbackSliderPosition,
  playbackSliderVolume,
  sharesSourceAudio,
  sourceAudioChoice,
  uploadLimitFromField,
  useMediaSettings,
  VIDEO_UPLOAD_LIMIT_MBIT,
  type AudioProcessingMode,
  type DeviceOption,
  type DuckingStrength,
  type MediaSettings,
} from "./settings.ts";
import { StreamProfileFields } from "./StreamProfileFields.tsx";
import { Troubleshooting } from "./Troubleshooting.tsx";

const percentOf = (volume: number) => Math.round(volume * 100);

export function MediaSettingsForm() {
  const t = useT(settingsTexts);
  return (
    <>
      <Devices />
      <Speaking />
      <Volume />
      <Video />
      <LiveSettings />
      <div className="setting-group">
        <VideoQuality />
        <FurtherFilters />
        <Troubleshooting />
        <PageRow area="diagnostics" label={t("area.diagnostics.label")} />
      </div>
    </>
  );
}

function Devices() {
  const t = useT(voiceSettings);
  const settings = useMediaSettings();
  const { devices, loaded, reveal } = useMediaDevices();
  const [failed, setFailed] = useState<{ audio?: boolean; video?: boolean }>(
    {},
  );
  const [test, setTest] = useState<"microphone" | "camera" | null>(null);
  const phone = useInstallation((s) => s.mobile);
  const capable = useCapabilities();
  const show = (kind: "audio" | "video") =>
    void reveal(kind).then((ok) =>
      setFailed((now) => ({ ...now, [kind]: !ok })),
    );
  const camerasNamed = loaded && !needsDeviceLabels(devices.videoinput);
  return (
    <SettingsGroup>
      <DeviceRow
        id="audio-input"
        setting="input"
        label={t("input.microphone")}
        devices={devices.audioinput}
        value={settings.audioInputId}
        onChange={(audioInputId) => settings.patch({ audioInputId })}
      >
        {loaded && needsDeviceLabels(devices.audioinput) ? (
          <Reveal
            hint={t(
              failed.audio
                ? "devices.revealMicFailed"
                : "devices.revealMicHint",
            )}
            action={t("devices.revealMic")}
            onReveal={() => show("audio")}
          />
        ) : null}
      </DeviceRow>
      {canChooseSpeaker() ? (
        <DeviceRow
          id="audio-output"
          setting="output"
          label={t("output.speaker")}
          devices={devices.audiooutput}
          value={settings.audioOutputId}
          onChange={(audioOutputId) => settings.patch({ audioOutputId })}
        />
      ) : (
        <SettingRow
          setting="output"
          label={t("output.speaker")}
          hint={t(phone ? "output.speakerPhone" : "output.speakerUnsupported")}
        />
      )}
      <DeviceRow
        id="video-input"
        setting="camera"
        label={t("camera.title")}
        devices={devices.videoinput}
        value={settings.videoInputId}
        onChange={(videoInputId) => settings.patch({ videoInputId })}
      >
        {loaded && needsDeviceLabels(devices.videoinput) ? (
          <Reveal
            hint={t(
              failed.video
                ? "devices.revealCameraFailed"
                : "devices.revealCameraHint",
            )}
            action={t("devices.revealCamera")}
            onReveal={() => show("video")}
          />
        ) : null}
      </DeviceRow>
      <div className="setting-actions">
        <Button size="sm" onClick={() => setTest("microphone")}>
          {t("input.testMicrophone")}
        </Button>
        {capable.camera && camerasNamed ? (
          <Button size="sm" onClick={() => setTest("camera")}>
            {t("camera.test")}
          </Button>
        ) : null}
      </div>
      {test === "microphone" ? (
        <MicrophoneTest onClose={() => setTest(null)} />
      ) : null}
      {test === "camera" ? <CameraTest onClose={() => setTest(null)} /> : null}
    </SettingsGroup>
  );
}

/** The browser names the devices only once it may use them. */
function Reveal({
  hint,
  action,
  onReveal,
}: {
  hint: string;
  action: string;
  onReveal: () => void;
}) {
  return (
    <div className="media-settings-reveal">
      <p>{hint}</p>
      <Button size="sm" onClick={onReveal}>
        {action}
      </Button>
    </div>
  );
}

function Speaking() {
  const t = useT(voiceSettings);
  const settings = useMediaSettings();
  const processing = useAudioProcessing();
  const mode = settings.processingMode;
  const mismatch = filterMismatch(mode, processing);
  const gain = percentOf(settings.inputGain);
  return (
    <SettingsGroup title={t("speaking.title")}>
      <PushToTalkSettings />
      <InputSensitivity />
      <StripRow<AudioProcessingMode>
        setting="noise-filter"
        label={t("input.filter")}
        hint={
          mismatch ? (
            <NoiseFilterFallback chosen={mode} mismatch={mismatch} />
          ) : mode === "browser" ? (
            t("input.filterBrowser")
          ) : mode === "enhanced" ? null : (
            t(AUDIO_PROCESSING[mode].hint)
          )
        }
        options={FILTER_STRIP.map((value) => ({
          value,
          label: t(AUDIO_PROCESSING[value].label),
        }))}
        value={mode === "browser" ? null : mode}
        onChange={(processingMode) => {
          // Standard or Strong picked again after it fell back: try again.
          if (isLocalFilter(processingMode) && processingMode === mode)
            retryNoiseFilter();
          settings.patch({ processingMode });
        }}
      />
      <SliderRow
        id="input-gain"
        setting="input-gain"
        label={t("input.gain")}
        max={200}
        mark={100}
        value={gain}
        shown={t("percent", { percent: gain })}
        onChange={(value) => settings.patch({ inputGain: value / 100 })}
      />
    </SettingsGroup>
  );
}

function Volume() {
  const t = useT(voiceSettings);
  const settings = useMediaSettings();
  const placeVoices = canPlaceVoices(settings.audioOutputId);
  const louder = settings.outputVolume > 1;
  return (
    <SettingsGroup title={t("volume.title")}>
      <VolumeRow
        id="output-volume"
        setting="call-volume"
        label={t("output.calls")}
        hint={louder ? t("output.callsHint") : null}
        volume={settings.outputVolume}
        onChange={(outputVolume) => settings.patch({ outputVolume })}
      />
      <VolumeRow
        id="source-audio-volume"
        setting="live-volume"
        label={t("output.liveSound")}
        volume={settings.sourceAudioMuted ? 0 : settings.sourceAudioVolume}
        onChange={(sourceAudioVolume) =>
          settings.patch({ sourceAudioVolume, sourceAudioMuted: false })
        }
      />
      <SelectRow<"off" | DuckingStrength>
        id="live-ducking"
        setting="ducking"
        label={t("output.ducking")}
        options={(["off", ...DUCKING_STRENGTHS] as const).map((value) => ({
          value,
          label: t(`output.ducking.${value}`),
        }))}
        value={settings.liveDucking ? settings.liveDuckingStrength : "off"}
        onChange={(value) =>
          settings.patch(
            value === "off"
              ? { liveDucking: false }
              : { liveDucking: true, liveDuckingStrength: value },
          )
        }
      />
      {settings.liveDucking ? (
        <SwitchRow
          id="live-ducking-own"
          label={t("output.duckingOwn")}
          checked={settings.liveDuckingOwn}
          onChange={(liveDuckingOwn) => settings.patch({ liveDuckingOwn })}
        />
      ) : null}
      <SwitchRow
        id="spatial-audio"
        setting="spatial"
        label={t("output.spatial")}
        hint={t(
          placeVoices ? "output.spatialHint" : "output.spatialUnsupported",
        )}
        checked={settings.spatialAudio}
        disabled={!placeVoices}
        onChange={(spatialAudio) => settings.patch({ spatialAudio })}
      />
    </SettingsGroup>
  );
}

function Video() {
  const t = useT(voiceSettings);
  const settings = useMediaSettings();
  const problem = useBackgroundProblem(({ effect, reason }) =>
    effect === settings.cameraBackground
      ? new BackgroundError(reason).message
      : null,
  );
  return (
    <SettingsGroup title={t("video.title")}>
      {backgroundSupported() || settings.cameraBackground !== "off" ? (
        <SelectRow
          id="camera-background"
          setting="background"
          label={t("camera.background")}
          hint={problem ? <span role="status">{problem}</span> : null}
          options={CAMERA_BACKGROUNDS.map((value) => ({
            value,
            label: t(`camera.background.${value}`),
          }))}
          value={settings.cameraBackground}
          onChange={(cameraBackground) => settings.patch({ cameraBackground })}
        />
      ) : null}
      <SwitchRow
        id="camera-preview"
        setting="camera-preview"
        label={t("camera.askFirst")}
        checked={settings.cameraPreview}
        onChange={(cameraPreview) => settings.patch({ cameraPreview })}
      />
    </SettingsGroup>
  );
}

/** What others see of a Live, and how one is shown here. */
export function LiveSettings() {
  const t = useT(voiceSettings);
  const settings = useMediaSettings();
  const capable = useCapabilities();
  return (
    <SettingsGroup setting="live" title={t("live.title")}>
      <SwitchRow
        id="auto-watch-lives"
        setting="auto-watch"
        label={t("live.autoWatch")}
        hint={t("live.autoWatchHint")}
        checked={settings.autoWatchLives}
        onChange={(autoWatchLives) => settings.patch({ autoWatchLives })}
      />
      <SwitchRow
        id="live-float"
        setting="live-float"
        label={t("output.liveFloat")}
        hint={t("output.liveFloatHint")}
        checked={settings.liveFloat}
        onChange={(liveFloat) => settings.patch({ liveFloat })}
      />
      <SwitchRow
        id="live-preview"
        setting="live-preview"
        label={t("live.preview")}
        hint={t("live.previewHint")}
        checked={settings.livePreview}
        onChange={(livePreview) => settings.patch({ livePreview })}
      />
      {/* The same choice sits in the Live menu of the call controls. */}
      <StripRow<MediaSettings["screenMode"]>
        setting="keep-sharp"
        label={t("live.weak")}
        options={[
          { value: "sharp", label: t("live.keepSharp") },
          { value: "smooth", label: t("live.keepSmooth") },
        ]}
        value={settings.screenMode}
        onChange={(screenMode) => settings.patch({ screenMode })}
      />
      {/* Only where a Live can carry sound; also in that menu. */}
      {capable.appAudio ? (
        <SwitchRow
          id="share-source-audio"
          setting="share-sound"
          label={t("live.shareSound")}
          hint={t("live.shareSoundHint")}
          checked={sharesSourceAudio(settings)}
          onChange={(on) =>
            settings.patch({ sourceAudioShare: sourceAudioChoice(on) })
          }
        />
      ) : null}
    </SettingsGroup>
  );
}

function VideoQuality() {
  const t = useT(voiceSettings);
  const settings = useMediaSettings();
  const automatic =
    settings.cameraProfile === "balanced" &&
    settings.screenProfile === "balanced" &&
    !settings.economyMode &&
    settings.videoUploadLimit === 0;
  return (
    <SettingsFold
      setting="video-quality"
      title={t("quality.title")}
      value={t(automatic ? "quality.auto" : "quality.adjusted")}
    >
      <SettingRow setting="camera-quality" label={t("quality.camera")}>
        <StreamProfileFields
          kind="camera"
          name="camera-stream-profile"
          value={settings.cameraProfile}
          apply={settings.cameraProfileApply}
          onChange={(cameraProfile) => settings.patch({ cameraProfile })}
        />
      </SettingRow>
      <SettingRow setting="live-quality" label={t("quality.live")}>
        <StreamProfileFields
          kind="screen"
          name="screen-stream-profile"
          value={settings.screenProfile}
          apply={settings.screenProfileApply}
          onChange={(screenProfile) => settings.patch({ screenProfile })}
        />
      </SettingRow>
      <SwitchRow
        id="economy-mode"
        setting="economy"
        label={t("upload.economy")}
        hint={t("upload.economyOff")}
        checked={settings.economyMode}
        onChange={(economyMode) =>
          settings.patch({ economyMode, quality: "normal" })
        }
      />
      <StripRow<"none" | "own">
        setting="video-limit"
        label={t("upload.videoLimit")}
        options={[
          { value: "none", label: t("upload.noLimit") },
          { value: "own", label: t("upload.customLimit") },
        ]}
        value={settings.videoUploadLimit > 0 ? "own" : "none"}
        onChange={(value) =>
          settings.patch({
            videoUploadLimit: value === "own" ? 10_000_000 : 0,
          })
        }
      />
      {settings.videoUploadLimit > 0 ? (
        <UploadLimitField
          limit={settings.videoUploadLimit}
          onLimit={(videoUploadLimit) => settings.patch({ videoUploadLimit })}
        />
      ) : null}
    </SettingsFold>
  );
}

function FurtherFilters() {
  const t = useT(voiceSettings);
  const settings = useMediaSettings();
  return (
    <SettingsFold setting="voice-processing" title={t("advanced.title")}>
      <SwitchRow
        id="aec"
        setting="echo"
        label={t("advanced.echo")}
        hint={t("advanced.echoHint")}
        checked={settings.echoCancellation}
        onChange={(echoCancellation) => settings.patch({ echoCancellation })}
      />
      <SwitchRow
        id="agc"
        setting="even-volume"
        label={t("advanced.autoGain")}
        hint={t("advanced.autoGainHint")}
        checked={
          settings.autoGainControl && settings.processingMode !== "original"
        }
        // Without a filter the microphone stays as it is.
        disabled={settings.processingMode === "original"}
        onChange={(autoGainControl) => settings.patch({ autoGainControl })}
      />
    </SettingsFold>
  );
}

function VolumeRow({
  id,
  setting,
  label,
  hint,
  volume,
  onChange,
}: {
  id: string;
  setting: string;
  label: string;
  hint?: ReactNode;
  volume: number;
  onChange: (volume: number) => void;
}) {
  const t = useT(voiceSettings);
  return (
    <SliderRow
      id={id}
      setting={setting}
      label={label}
      hint={hint}
      max={PLAYBACK_SLIDER_MAX}
      // 100 % sits in the middle; above it, up to MAX_PLAYBACK_VOLUME.
      mark={MAX_PLAYBACK_VOLUME > 1 ? playbackSliderPosition(1) : undefined}
      value={playbackSliderPosition(volume)}
      shown={t("percent", { percent: percentOf(volume) })}
      onChange={(position) => onChange(playbackSliderVolume(position))}
    />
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
    <div className="setting-row stream-upload-limit">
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
      <span className="setting-hint">{t("upload.customLimitUnit")}</span>
      {error ? (
        <span id={`${id}-error`} className="ui-field-error" role="alert">
          {error}
        </span>
      ) : null}
    </div>
  );
}

/** A device field: the system's choice, then the devices the browser
 * lists (devices.ts). */
function DeviceRow({
  id,
  setting,
  label,
  devices,
  value,
  onChange,
  children,
}: {
  id: string;
  setting: string;
  label: string;
  devices: DeviceOption[];
  value: string;
  onChange: (value: string) => void;
  children?: ReactNode;
}) {
  const choices = deviceChoices(devices, value);
  return (
    <>
      <SelectRow
        id={id}
        setting={setting}
        label={label}
        value={choices.value}
        onChange={onChange}
        options={choices.options.map(({ id, label }) => ({ value: id, label }))}
      />
      {children}
    </>
  );
}
