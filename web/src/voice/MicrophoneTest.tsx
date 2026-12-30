import { useEffect, useId, useRef, useState } from "react";
import { WarningIcon } from "../components/Icons.tsx";
import { Modal } from "../components/Modal.tsx";
import { SelectRow, SettingRow } from "../components/SettingsRows.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Strip } from "../components/ui/Strip.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import {
  createMicrophoneComparison,
  type ComparisonState,
  type ComparisonClips,
} from "./microphoneComparison.ts";
import { filterMismatch, retryNoiseFilter } from "./audioProcessing.ts";
import { NoiseFilterFallback } from "./NoiseFilterFallback.tsx";
import { deviceChoices, useMediaDevices } from "./devices.ts";
import {
  AUDIO_PROCESSING,
  FILTER_STRIP,
  isLocalFilter,
  useMediaSettings,
  type AudioProcessingMode,
} from "./settings.ts";
import { muteForMicrophoneTest, useVoice } from "./session.ts";
import "./quality.css";
import "./room.css";

export function MicrophoneTest({ onClose }: { onClose: () => void }) {
  const t = useT(voiceSettings);
  const tc = useT(common);
  const session = useRef<ReturnType<typeof createMicrophoneComparison> | null>(
    null,
  );
  const id = useId();
  const [state, setState] = useState<ComparisonState>(() => ({
    phase: "idle",
    message: "",
  }));
  const [levels, setLevels] = useState({
    before: 0,
    after: 0,
    clipping: false,
    silent: false,
  });
  const [clips, setClips] = useState<ComparisonClips | null>(null);
  const [recording, setRecording] = useState(false);
  const processingMode = useMediaSettings((s) => s.processingMode);
  const inputId = useMediaSettings((s) => s.audioInputId);
  const { devices } = useMediaDevices();
  const microphone = deviceChoices(devices.audioinput, inputId);
  const patch = useMediaSettings((s) => s.patch);
  const running = state.phase === "active" || state.phase === "pending";
  const mismatch = state.processing
    ? filterMismatch(processingMode, state.processing)
    : null;
  /** Standard or Strong again after it fell back: the test (and a call)
   * try again. */
  function retry() {
    if ((retryNoiseFilter() || mismatch?.retry) && running) start();
  }
  useEffect(() => () => session.current?.stop(), []);
  const inCall = useVoice((s) => s.status === "joined");
  useEffect(() => (running ? muteForMicrophoneTest() : undefined), [running]);
  function start() {
    session.current?.stop();
    session.current = createMicrophoneComparison(useMediaSettings.getState(), {
      state: setState,
      levels: setLevels,
      clips: setClips,
      recording: setRecording,
    });
    void session.current.start();
  }
  function stop() {
    session.current?.stop();
    setLevels({ before: 0, after: 0, clipping: false, silent: false });
    setState({
      phase: "idle",
      message: t("micTest.stopped"),
    });
  }
  function close() {
    session.current?.stop();
    onClose();
  }
  return (
    <Modal
      open
      onClose={close}
      title={t("micTest.title")}
      footer={
        <>
          <Button variant="ghost" onClick={close}>
            {tc("close")}
          </Button>
          {running ? (
            <Button onClick={stop}>{t("micTest.stop")}</Button>
          ) : (
            <Button variant="primary" onClick={start}>
              {t("micTest.start")}
            </Button>
          )}
        </>
      }
    >
      <div className="microphone-test">
        <p className="setting-hint">
          {t(inCall ? "micTest.mutedInCall" : "micTest.local")}
        </p>
        <div className="microphone-test__level">
          <label htmlFor={`${id}-before`}>{t("micTest.inputLevel")}</label>
          <meter id={`${id}-before`} min={0} max={100} value={levels.before}>
            {levels.before}%
          </meter>
        </div>
        {/* A microphone that delivers nothing says so under the level it
            explains, as in a call; the line under the filters keeps
            saying which one runs (GEL-515). */}
        <div role="status" className="microphone-test__silent">
          {state.phase === "active" && levels.silent ? (
            <p className="voice-quick-warning">
              <WarningIcon size={14} />
              <span>{t("micTest.silent")}</span>
            </p>
          ) : null}
        </div>
        <div className="microphone-test__level">
          <label htmlFor={`${id}-after`}>{t("micTest.processed")}</label>
          <meter id={`${id}-after`} min={0} max={100} value={levels.after}>
            {levels.after}%
          </meter>
        </div>
        {/* "Wähle ein anderes" has its place here: a running test starts
            over on the new microphone. */}
        <SelectRow
          label={t("input.microphone")}
          options={microphone.options.map(({ id, label }) => ({
            value: id,
            label,
          }))}
          value={microphone.value}
          onChange={(audioInputId) => {
            patch({ audioInputId });
            if (running) start();
          }}
        />
        <SettingRow label={t("micTest.processing")}>
          <Strip<AudioProcessingMode>
            label={t("micTest.processing")}
            options={FILTER_STRIP.map((value) => ({
              value,
              label: t(AUDIO_PROCESSING[value].label),
            }))}
            value={processingMode === "browser" ? null : processingMode}
            onChange={(mode) => {
              if (mode === processingMode) {
                if (isLocalFilter(mode)) retry();
                return;
              }
              patch({ processingMode: mode });
              // A running test compares with the new mode straight away.
              if (running) start();
            }}
          />
        </SettingRow>
        {mismatch ? (
          <NoiseFilterFallback
            chosen={processingMode}
            mismatch={mismatch}
            onRetry={retry}
          />
        ) : (
          <p role="status" className="setting-hint">
            {state.message}
          </p>
        )}
        {levels.clipping && (
          <p role="status" className="setting-hint">
            {t("micTest.clipping")}
          </p>
        )}
        {state.phase === "active" && (
          <div className="setting-actions">
            <Button
              size="sm"
              onClick={() =>
                recording
                  ? session.current?.endRecording()
                  : session.current?.record()
              }
            >
              {recording
                ? t("micTest.stopRecording")
                : t("micTest.startRecording")}
            </Button>
            {recording && (
              <p role="status" className="setting-hint">
                {t("micTest.recording")}
              </p>
            )}
          </div>
        )}
        {clips && (
          <section
            className="microphone-test__clips"
            aria-label={t("micTest.comparison")}
          >
            <label>
              {t("micTest.inputClip")}
              <audio controls src={clips.before} />
            </label>
            <label>
              {t("micTest.processed")}
              <audio controls src={clips.after} />
            </label>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => session.current?.clearClips()}
            >
              {t("micTest.deleteClips")}
            </Button>
          </section>
        )}
      </div>
    </Modal>
  );
}
