// The quick call settings. Before a call the voice page's gear opens the
// devices and the noise filter; in a call the angle in the call bar's
// microphone opens the microphone with its level, the noise filter and,
// where it counts, push-to-talk's key. The headset's is the mixer
// (Mixer.tsx). Everything else is in the settings, linked at the bottom.

import { useId, useRef, useState } from "react";

import { dialogFocusWhen } from "../components/dialogFocus.ts";
import { GearIcon, WarningIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { Select } from "../components/ui/Select.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useTooltip } from "../components/ui/Tooltip.tsx";
import { useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { filterMismatch, useAudioProcessing } from "./audioProcessing.ts";
import { CallMenuItem } from "./callMenu.tsx";
import { useCapabilities } from "./capabilities.ts";
import {
  deviceChoices,
  needsDeviceLabels,
  onlyDevice,
  useMediaDevices,
} from "./devices.ts";
import { useOpenMediaSettings } from "./mediaSettingsLink.ts";
import { NoiseFilterFallback } from "./NoiseFilterFallback.tsx";
import { useVoice } from "./session.ts";
import {
  useCallShortcut,
  useMediaSettings,
  type AudioProcessingMode,
} from "./settings.ts";
import { useSilentMic } from "./silentMic.ts";
import { useOwnLevel } from "./speaking.ts";
import { SpeakerField } from "./SpeakerField.tsx";
import { useShortcutRecorder } from "./useShortcutRecorder.ts";
import { useVoicePolicy } from "./voicePolicy.ts";
import "./room.css";

/** The gear that opens the quick settings. */
export function QuickCallSettingsButton({ className }: { className?: string }) {
  const t = useT(voiceSettings);
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const tip = useTooltip({ label: t("quick.callSettings"), disabled: open });
  return (
    <>
      <IconButton
        {...tip.trigger}
        ref={anchor}
        label={t("quick.callSettings")}
        title={false}
        aria-haspopup="dialog"
        aria-expanded={open}
        icon={<GearIcon size={18} />}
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

export function QuickCallSettings({ onMore }: { onMore: () => void }) {
  const t = useT(voiceSettings);
  const id = useId();
  const chosen = useMediaSettings((s) => s.videoInputId);
  const patch = useMediaSettings((s) => s.patch);
  const capable = useCapabilities();
  const { devices, loaded, reveal } = useMediaDevices();
  const camera = deviceChoices(devices.videoinput, chosen);
  return (
    <div className="voice-quick">
      <MicrophoneField />
      <SpeakerField />
      {capable.camera ? (
        <div className="voice-quick-field">
          <label htmlFor={id}>{t("camera.title")}</label>
          <Select
            id={id}
            value={camera.value}
            onChange={(event) => patch({ videoInputId: event.target.value })}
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
      <NoiseFilter />
      <PushToTalkKey />
      <AudioSettingsLink onMore={onMore} />
    </div>
  );
}

/** The microphone's menu in the call bar. */
export function MicrophoneSettings({
  focusField = true,
  onMore,
}: {
  /** Opened from the keyboard: the microphone's select takes the focus
   * (and shows its ring); else the panel does. */
  focusField?: boolean;
  onMore: () => void;
}) {
  return (
    <div
      className="voice-quick"
      tabIndex={-1}
      {...dialogFocusWhen(!focusField)}
    >
      <MicrophoneField bare focus={focusField} />
      <NoiseFilter />
      <PushToTalkKey />
      <AudioSettingsLink onMore={onMore} />
    </div>
  );
}

/** The microphone, in a call with what it sends right now, and what is wrong
 * with it. */
function MicrophoneField({
  bare = false,
  focus = false,
}: {
  /** Without its word above: in the microphone's own menu. */
  bare?: boolean;
  focus?: boolean;
}) {
  const t = useT(voiceSettings);
  const id = useId();
  const chosen = useMediaSettings((s) => s.audioInputId);
  const patch = useMediaSettings((s) => s.patch);
  const live = useVoice(
    (s) => s.status === "joined" && (s.mic === "live" || s.mic === "ptt-idle"),
  );
  const silent = useSilentMic((s) => s.silent) && live;
  const { devices, loaded, reveal } = useMediaDevices();
  const microphone = deviceChoices(devices.audioinput, chosen);
  const [denied, setDenied] = useState(false);
  const nameless = loaded && needsDeviceLabels(devices.audioinput);
  return (
    <div className="voice-quick-field">
      {bare ? null : <label htmlFor={id}>{t("input.microphone")}</label>}
      <Select
        id={id}
        aria-label={bare ? t("input.microphone") : undefined}
        {...dialogFocusWhen(focus)}
        value={microphone.value}
        aria-describedby={silent ? `${id}-silent` : undefined}
        onChange={(event) => patch({ audioInputId: event.target.value })}
      >
        {microphone.options.map((option) => (
          <option key={option.id} value={option.id}>
            {option.label}
          </option>
        ))}
      </Select>
      {live ? <SendLevel /> : null}
      {silent ? (
        <p id={`${id}-silent`} className="voice-quick-warning">
          <WarningIcon size={14} />
          <span>{t("quick.noSignal")}</span>
        </p>
      ) : null}
      {/* The select alone does not say that nothing else was found
          (GEL-515); while the browser hides the names it may list one. */}
      {loaded && !nameless && onlyDevice(devices.audioinput) ? (
        <p className="voice-quick-note">{t("quick.noOtherMic")}</p>
      ) : null}
      {nameless ? (
        <div className="voice-quick-reveal">
          {denied ? <span>{t("quick.micDenied")}</span> : null}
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
  );
}

function AudioSettingsLink({ onMore }: { onMore: () => void }) {
  const t = useT(voiceSettings);
  const openSettings = useOpenMediaSettings();
  return (
    <div className="voice-quick-end">
      <CallMenuItem
        plain
        icon={<GearIcon size={16} />}
        label={t("quick.audioSettings")}
        onSelect={() => {
          onMore();
          openSettings("audio");
        }}
      />
    </div>
  );
}

/** The filter that ran before the switch went off: on brings it back. */
let filterBefore: AudioProcessingMode = "enhanced";

/** On or off. Which filter it is stays a matter of the settings; one that
 * does not run as chosen says so here too. */
function NoiseFilter() {
  const t = useT(voiceSettings);
  const chosen = useMediaSettings((s) => s.processingMode);
  const patch = useMediaSettings((s) => s.patch);
  const mismatch = filterMismatch(chosen, useAudioProcessing());
  return (
    <div className="voice-quick-field">
      <Switch
        label={t("quick.noiseFilter")}
        checked={chosen !== "original"}
        onChange={(event) => {
          if (!event.target.checked) filterBefore = chosen;
          patch({
            processingMode: event.target.checked ? filterBefore : "original",
          });
        }}
      />
      {mismatch ? (
        <NoiseFilterFallback
          className="voice-quick-note"
          chosen={chosen}
          mismatch={mismatch}
        />
      ) : null}
    </div>
  );
}

/** With push-to-talk the key it needs, taken right here: without one the
 * microphone stays closed. */
function PushToTalkKey() {
  const t = useT(voiceSettings);
  const policy = useVoicePolicy();
  const keys = useCallShortcut("pushToTalk");
  const [recording, setRecording] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  useShortcutRecorder(recording ? "pushToTalk" : null, {
    onEnd: () => setRecording(false),
    onRefused: (_, text) => setRefused(text),
  });
  if (policy.input !== "ptt") return null;
  const note =
    refused ??
    (!keys && !recording
      ? t("quick.noKey")
      : policy.voiceActivity
        ? null
        : t("ptt.onlyHere"));
  return (
    <div className="voice-quick-field">
      <div className="voice-quick-key">
        <span>{t("ptt.ptt")}</span>
        <Button
          size="sm"
          aria-pressed={recording}
          onClick={() => {
            setRefused(null);
            setRecording((now) => !now);
          }}
        >
          {recording || !keys ? t("quick.pressKey") : keys.text}
        </Button>
      </div>
      {note ? (
        <p role="status" className="voice-quick-note">
          {note}
        </p>
      ) : null}
    </div>
  );
}

/** What the call sends right now, as the call bar's microphone fills with
 * it (speaking.ts). */
function SendLevel() {
  const t = useT(voiceSettings);
  const level = useOwnLevel((s) => s.level);
  return (
    <meter
      className="voice-quick-level"
      min={0}
      max={100}
      low={8}
      value={level}
      aria-label={t("quick.sendLevel")}
    />
  );
}
