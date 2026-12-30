import { useEffect, useId, useRef, useState } from "react";
import { WarningIcon } from "../components/Icons.tsx";
import { Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { ChoiceRow, Choices } from "../components/ui/ChoiceRow.tsx";
import { Select } from "../components/ui/Select.tsx";
import { useT } from "../i18n/catalog.ts";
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
  isLocalFilter,
  useMediaSettings,
  type AudioProcessingMode,
} from "./settings.ts";
import { muteForMicrophoneTest, useVoice } from "./session.ts";
import "./room.css";

export function MicrophoneTest({ onClose }: { onClose: () => void }) {
  const t = useT(voiceSettings);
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
  const modes = AUDIO_PROCESSING;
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
          {state.phase === "active" ? (
            <Button
              variant="secondary"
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
          ) : null}
          {running ? (
            <Button variant="secondary" onClick={stop}>
              {t("micTest.stop")}
            </Button>
          ) : (
            <Button variant="primary" onClick={start}>
              {t("micTest.start")}
            </Button>
          )}
        </>
      }
    >
      <div className="voice-microphone-test">
        <p className="voice-room-muted">{t("micTest.local")}</p>
        {inCall ? (
          <p className="voice-room-muted">{t("micTest.mutedInCall")}</p>
        ) : null}
        {/* "Wähle ein anderes" has its place here: a running test starts
            over on the new microphone. */}
        <div className="voice-quick-field">
          <label htmlFor={`${id}-device`}>{t("input.microphone")}</label>
          <Select
            id={`${id}-device`}
            value={microphone.value}
            onChange={(event) => {
              patch({ audioInputId: event.target.value });
              if (running) start();
            }}
          >
            {microphone.options.map((option) => (
              <option key={option.id} value={option.id}>
                {option.label}
              </option>
            ))}
          </Select>
        </div>
        <Choices legend={t("micTest.processing")}>
          {(Object.keys(modes) as AudioProcessingMode[]).map((mode) => (
            <ChoiceRow
              key={mode}
              name={`${id}-processing`}
              label={t(modes[mode].label)}
              checked={processingMode === mode}
              onChange={() => {
                patch({ processingMode: mode });
                // A running test compares with the new mode straight away.
                if (running) start();
              }}
              onClick={() => {
                if (isLocalFilter(mode) && processingMode === mode) retry();
              }}
            />
          ))}
        </Choices>
        <div className="voice-microphone-test-level">
          <label htmlFor={`${id}-before`}>{t("micTest.inputLevel")}</label>
          <meter id={`${id}-before`} min={0} max={100} value={levels.before}>
            {levels.before}%
          </meter>
        </div>
        {/* A microphone that delivers nothing says so under the level it
            explains, as in a call; the line under the levels keeps saying
            which filter runs (GEL-515). */}
        <div role="status">
          {state.phase === "active" && levels.silent ? (
            <p className="voice-quick-warning">
              <WarningIcon size={14} />
              <span>{t("micTest.silent")}</span>
            </p>
          ) : null}
        </div>
        <div className="voice-microphone-test-level">
          <label htmlFor={`${id}-after`}>{t("micTest.processed")}</label>
          <meter id={`${id}-after`} min={0} max={100} value={levels.after}>
            {levels.after}%
          </meter>
        </div>
        {mismatch ? (
          <NoiseFilterFallback
            chosen={processingMode}
            mismatch={mismatch}
            onRetry={retry}
          />
        ) : (
          <p role="status" className="voice-room-muted">
            {state.message}
          </p>
        )}
        {levels.clipping && <p role="status">{t("micTest.clipping")}</p>}
        {recording && <p role="status">{t("micTest.recording")}</p>}
        {clips && (
          <section
            className="voice-microphone-test-clips"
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
