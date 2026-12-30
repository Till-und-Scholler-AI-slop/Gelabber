// Voice diagnostics, the "Diagnose" section at the end of Settings → Audio;
// the call bar's connection popover links there. On top how microphone,
// connection and speaker do in this call; the figures behind it fold under
// "Technische Angaben". Without a call there is nothing to measure.

import type { ReactNode } from "react";

import {
  MicIcon,
  SignalIcon,
  SpeakerIcon,
  WarningIcon,
} from "../components/Icons.tsx";
import { notify } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { useT, type TFunction } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { diagnostics } from "../i18n/catalogs/diagnostics.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { formatNumber } from "../i18n/format.ts";
import {
  useAudioProcessing,
  useInputGate,
  type GateMode,
  type GateReport,
} from "./audioProcessing.ts";
import type { StrongInfo } from "./deepFilterNet.ts";
import { copyText } from "../servers/clipboard.ts";
import { canChooseSpeaker } from "./capabilities.ts";
import {
  flowGroups,
  lossTone,
  useConnectionVerdict,
  VERDICT_TEXT,
  type FlowGroup,
} from "./connectionSummary.ts";
import { deviceChoices, useMediaDevices } from "./devices.ts";
import { useSilentMic } from "./silentMic.ts";
import { showsMuted, useVoice } from "./voiceStore.ts";
import {
  VIDEO_MAX_FPS,
  videoSendBudget,
  useMediaSettings,
} from "./settings.ts";
import {
  CALL_QUALITY_LIMITS,
  PHASE_LABEL,
  SOURCE_LABEL,
  buildDiagnosticExport,
  callQuality,
  formatBps,
  formatClock,
  formatCount,
  formatMs,
  formatQualityLimit,
  formatRatio,
  unknownValue,
  useVoiceDiagnostics,
  type ConnectionSnapshot,
  type FlowStats,
  type VideoChoice,
} from "./diagnostics.ts";
import { useOpenMediaSettings } from "./mediaSettingsLink.ts";
import { callAudioBitrate } from "./voicePolicy.ts";
import "./connection.css";
import "./quality.css";

type T = TFunction<typeof diagnostics.de>;

const onOff = (t: T, value: boolean | null | undefined) =>
  value === null || value === undefined
    ? "–"
    : value
      ? t("value.on")
      : t("value.off");

const yesNo = (t: T, value: boolean | null | undefined) =>
  value === null || value === undefined
    ? "–"
    : value
      ? t("value.yes")
      : t("value.no");

/** A figure the browser did not report reads as a dash, not "unbekannt". */
const known = (text: string) => (text === unknownValue() ? "–" : text);

export function VoiceDiagnostics() {
  const t = useT(diagnostics);
  const inCall = useVoice((s) => s.status === "joined");
  return (
    <section aria-label={t("ui.label")} className="voice-diagnostics">
      {inCall ? (
        <>
          <Results />
          <UploadTip />
          <Technical />
        </>
      ) : (
        <>
          <p className="connection-idle">{t("flows.idle")}</p>
          <DownloadButton />
        </>
      )}
    </section>
  );
}

function DownloadButton() {
  const t = useT(diagnostics);
  return (
    <Button
      size="sm"
      onClick={downloadDiagnostics}
      title={t("ui.downloadTitle")}
    >
      {t("ui.download")}
    </Button>
  );
}

/** What is wrong with the microphone, the connection and the speaker, or
 * that nothing is. */
function Results() {
  const t = useT(diagnostics);
  const ts = useT(voiceSettings);
  const microphone = useMicrophoneResult();
  const verdict = useConnectionVerdict();
  const speaker = useSpeakerResult();
  return (
    <dl className="connection-results">
      <Result
        icon={<MicIcon size={18} />}
        label={t("mic.title")}
        {...microphone}
      />
      <Result
        icon={<SignalIcon size={18} />}
        label={t("status.label")}
        said={verdict === "good" ? t("result.good") : t(VERDICT_TEXT[verdict])}
        bad={verdict === "loss" || verdict === "delay"}
      />
      <Result
        icon={<SpeakerIcon size={18} />}
        label={ts("output.speaker")}
        {...speaker}
      />
    </dl>
  );
}

function Result({
  icon,
  label,
  said,
  bad,
}: {
  icon: ReactNode;
  label: string;
  said: string;
  bad: boolean;
}) {
  return (
    <div data-bad={bad || undefined}>
      <dt>
        <span aria-hidden="true">{icon}</span>
        {label}
      </dt>
      <dd>
        {bad ? <WarningIcon size={15} aria-hidden="true" /> : null}
        {said}
      </dd>
    </div>
  );
}

function useMicrophoneResult(): { said: string; bad: boolean } {
  const t = useT(diagnostics);
  const tv = useT(voice);
  const mic = useVoice((s) => s.mic);
  const muted = useVoice(showsMuted);
  const deafened = useVoice((s) => s.deafened);
  const silent = useSilentMic((s) => s.silent);
  if (mic === "denied") return { said: tv("mic.blocked"), bad: true };
  if (mic === "unavailable") return { said: tv("mic.notFound"), bad: true };
  if (muted || deafened) return { said: tv("controls.muted"), bad: false };
  if (silent) return { said: tv("controls.micSilent"), bad: true };
  return { said: t("result.works"), bad: false };
}

function useSpeakerResult(): { said: string; bad: boolean } {
  const t = useT(diagnostics);
  const tv = useT(voice);
  const deafened = useVoice((s) => s.deafened);
  const chosen = useMediaSettings((s) => s.audioOutputId);
  const { devices, loaded } = useMediaDevices();
  if (deafened) return { said: tv("controls.deafened"), bad: false };
  // Not every browser lists its speakers; that is no fault of theirs.
  if (!canChooseSpeaker() || !loaded)
    return { said: t("result.works"), bad: false };
  if (devices.audiooutput.length === 0)
    return { said: t("result.noSpeaker"), bad: true };
  const { value, options } = deviceChoices(devices.audiooutput, chosen);
  const name = options.find((option) => option.id === value)?.label;
  return { said: name ?? t("result.works"), bad: false };
}

/** The figures behind the results, to read, to copy or to save. */
function Technical() {
  const tc = useT(common);
  const tv = useT(voice);
  return (
    <details className="media-disclosure is-plain">
      <summary>{tv("stats.label")}</summary>
      <div className="connection-technical">
        <div className="connection-technical-actions">
          <Button
            size="sm"
            onClick={() => {
              void copyText(diagnosticText()).then((copied) => {
                if (copied) notify(tc("copied"));
              });
            }}
          >
            {tc("copy")}
          </Button>
          <DownloadButton />
        </div>
        <Flows />
        <Microphone />
        <Debug />
      </div>
    </details>
  );
}

/** Loss on the way out of a weak call: the economy mode is the setting
 * that helps, and it sits on the video tab. */
function UploadTip() {
  const t = useT(diagnostics);
  const sample = useVoiceDiagnostics((state) => state.latest?.voice ?? null);
  const measuring = useVoiceDiagnostics((state) => state.polling.voice);
  const economy = useMediaSettings((s) => s.economyMode);
  const openSettings = useOpenMediaSettings();
  const quality = measuring ? callQuality(sample) : null;
  const sendLoss = Math.max(
    0,
    ...(sample?.flows ?? [])
      .filter((flow) => flow.direction === "send")
      .map((flow) => flow.packetLoss ?? 0),
  );
  if (
    economy ||
    !quality ||
    quality.level > 2 ||
    sendLoss < CALL_QUALITY_LIMITS.loss[0]
  )
    return null;
  return (
    <div className="connection-tip">
      <p>{t("tip.text")}</p>
      <Button size="sm" onClick={() => openSettings("video")}>
        {t("tip.action")}
      </Button>
    </div>
  );
}

function Flows() {
  const t = useT(diagnostics);
  const latest = useVoiceDiagnostics((state) => state.latest);
  const polling = useVoiceDiagnostics((state) => state.polling);
  const mediaSettings = useMediaSettings();
  const audioCap = callAudioBitrate();
  const videoCap = videoSendBudget(mediaSettings);
  const groups = [
    ...flowGroups(latest?.voice ?? null, "voice"),
    ...flowGroups(latest?.watch ?? null, "watch"),
  ];
  const measuring = polling.voice || polling.watch;
  const limits = [
    audioCap === null
      ? null
      : t("flows.limitVoice", { bitrate: formatBps(audioCap) }),
    videoCap === null
      ? null
      : t("flows.limitVideo", { bitrate: formatBps(videoCap) }),
  ].filter((limit) => limit !== null);
  return (
    <section aria-labelledby="connection-flows-title">
      <div className="connection-block-head">
        <h3 id="connection-flows-title">{t("flows.title")}</h3>
        {groups.length > 0 && !measuring ? (
          <span>{t("flows.lastMeasurement")}</span>
        ) : null}
      </div>
      {groups.length === 0 ? (
        <p className="connection-empty">{t("flows.waiting")}</p>
      ) : (
        <div className="connection-flows-box">
          <table className="connection-flows">
            <thead>
              <tr>
                <th scope="col">{t("flows.track")}</th>
                <th scope="col" className="is-codec">
                  {t("flows.codec")}
                </th>
                <th scope="col" className="is-number">
                  {t("flows.bitrate")}
                </th>
                <th scope="col" className="is-number">
                  {t("flows.loss")}
                </th>
                <th scope="col" className="is-number">
                  {t("flows.jitter")}
                </th>
              </tr>
            </thead>
            <tbody>
              {groups.map((group) => (
                <FlowRow key={group.key} group={group} />
              ))}
            </tbody>
          </table>
        </div>
      )}
      <p className="connection-note">
        {limits.length === 0
          ? t("flows.noLimit")
          : t("flows.limits", {
              count: limits.length,
              limits: limits.join(", "),
            })}{" "}
        {t("flows.maxFps", { fps: VIDEO_MAX_FPS })}
      </p>
    </section>
  );
}

function FlowRow({ group }: { group: FlowGroup }) {
  const t = useT(diagnostics);
  const send = group.direction === "send";
  const count =
    group.count < 2
      ? null
      : send && group.kind === "video"
        ? t("flows.layers", { count: group.count })
        : `×${group.count}`;
  const picture =
    group.kind === "video"
      ? [
          group.width !== null && group.height !== null
            ? `${group.width}×${group.height}`
            : null,
          group.fps !== null ? `${formatCount(group.fps)} FPS` : null,
        ].filter(Boolean)
      : [];
  return (
    <tr>
      <th scope="row">
        <span className="connection-dir" aria-hidden="true">
          {send ? "↑" : "↓"}
        </span>
        <span className="sr-only">
          {send ? t("flows.sending") : t("flows.receiving")}{" "}
        </span>
        {group.name}
        {count ? <small> {count}</small> : null}
        {picture.length > 0 || group.limitedBy ? (
          <span className="connection-flow-sub">
            {picture.length > 0 ? <span>{picture.join(" · ")}</span> : null}
            {group.limitedBy ? (
              <span className="connection-chip">
                {t("flows.limitedBy", {
                  reason: formatQualityLimit(group.limitedBy),
                })}
              </span>
            ) : null}
          </span>
        ) : null}
      </th>
      <td className="is-codec">{group.codec ?? "–"}</td>
      <td className="is-number">{known(formatBps(group.bitrateBps))}</td>
      <td
        className="is-number"
        data-tone={group.loss === null ? undefined : lossTone(group.loss)}
      >
        {known(formatRatio(group.loss))}
      </td>
      <td className="is-number">{known(formatMs(group.jitterMs))}</td>
    </tr>
  );
}

/** The gate as set, and whether it lets the microphone through now. */
function gateText(t: T, mode: GateMode | null, report: GateReport | null) {
  if (mode === null) return t("mic.gateNone");
  if (mode === "off") return t("mic.gateOff");
  const setting =
    mode === "auto"
      ? t("mic.gateAuto")
      : t("mic.gateManual", {
          db: Math.round(
            report?.thresholdDb ?? useMediaSettings.getState().gateThresholdDb,
          ),
        });
  return report
    ? `${setting}, ${t(report.open ? "mic.gateOpen" : "mic.gateClosed")}`
    : setting;
}

/** DFN3's time per 10 ms block, or why Strong runs as Standard (GEL-28). */
function strongText(t: T, strong: StrongInfo) {
  const ms = (value: number) =>
    formatNumber(value, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
  if (strong.fallback) {
    const reason = t(`strong.reason.${strong.fallback}`);
    return strong.dfnMs === null
      ? t("mic.strongOff", { reason })
      : t("mic.strongOffTime", { reason, ms: ms(strong.dfnMs) });
  }
  if (strong.dfnMs === null) return t("mic.strongWaiting");
  const text = t("mic.strongTime", {
    ms: ms(strong.dfnMs),
    max: ms(strong.maxMs ?? strong.dfnMs),
  });
  return strong.clock === "date" ? `${text}; ${t("mic.strongCoarse")}` : text;
}

function Microphone() {
  const t = useT(diagnostics);
  const processing = useAudioProcessing();
  const gate = useInputGate((state) => state.report);
  const format = [
    processing.sampleRate === null
      ? null
      : t("mic.kiloHertz", { rate: processing.sampleRate / 1000 }),
    processing.channels === null
      ? null
      : processing.channels === 1
        ? t("mic.mono")
        : processing.channels === 2
          ? t("mic.stereo")
          : t("mic.channels", { count: processing.channels }),
  ].filter(Boolean);
  return (
    <section aria-labelledby="connection-mic-title">
      <div className="connection-block-head">
        <h3 id="connection-mic-title">{t("mic.title")}</h3>
      </div>
      <dl className="connection-facts">
        <div className="is-wide">
          <dt>{t("mic.processing")}</dt>
          <dd>{processing.message}</dd>
        </div>
        {processing.strong && (
          <div className="is-wide">
            <dt>{t("mic.strong")}</dt>
            <dd>{strongText(t, processing.strong)}</dd>
          </div>
        )}
        <div>
          <dt>{t("mic.format")}</dt>
          <dd>{format.length > 0 ? format.join(", ") : "–"}</dd>
        </div>
        <div>
          <dt>{t("mic.echo")}</dt>
          <dd>{onOff(t, processing.echoCancellation)}</dd>
        </div>
        <div>
          <dt>{t("mic.noise")}</dt>
          <dd>{onOff(t, processing.noiseSuppression)}</dd>
        </div>
        <div>
          <dt>{t("mic.autoGain")}</dt>
          <dd>{onOff(t, processing.autoGainControl)}</dd>
        </div>
        <div>
          <dt>{t("mic.gain")}</dt>
          <dd>
            {t("percent", { percent: Math.round(processing.inputGain * 100) })}
          </dd>
        </div>
        <div>
          <dt>{t("mic.buffer")}</dt>
          <dd>
            {processing.addedBufferMs === null
              ? "–"
              : `${processing.addedBufferMs} ms`}
          </dd>
        </div>
        <div>
          <dt>{t("mic.gate")}</dt>
          <dd>
            {processing.actual === null
              ? "–"
              : gateText(t, processing.gate, gate)}
          </dd>
        </div>
      </dl>
    </section>
  );
}

function Debug() {
  const t = useT(diagnostics);
  const latest = useVoiceDiagnostics((state) => state.latest);
  const samples = useVoiceDiagnostics((state) => state.samples);
  const phases = useVoiceDiagnostics((state) => state.phases);
  const events = useVoiceDiagnostics((state) => state.events);
  const polling = useVoiceDiagnostics((state) => state.polling);
  const processing = useAudioProcessing();
  const flows = [
    ...(latest?.voice?.flows ?? []).map((flow) => ({ flow, watch: false })),
    ...(latest?.watch?.flows ?? []).map((flow) => ({ flow, watch: true })),
  ];
  return (
    <div className="connection-debug">
      {latest?.caps.video ? (
        <section>
          <h4>{t("debug.video")}</h4>
          <VideoFacts video={latest.caps.video} />
        </section>
      ) : null}
      <section>
        <h4>{t("debug.connections")}</h4>
        <dl className="connection-facts">
          <Transport
            title={t("source.voice")}
            snapshot={latest?.voice ?? null}
            live={polling.voice}
          />
          <Transport
            title={t("source.watch")}
            snapshot={latest?.watch ?? null}
            live={polling.watch}
          />
          <div className="is-wide">
            <dt>{t("debug.audioGraph")}</dt>
            <dd>{processing.contextState ?? t("debug.noGraph")}</dd>
          </div>
        </dl>
      </section>
      <section>
        <h4>{t("debug.tracks")}</h4>
        {flows.length === 0 ? (
          <p>{t("debug.noRtp")}</p>
        ) : (
          <ul className="connection-flow-lines">
            {flows.map(({ flow, watch }, index) => (
              <li
                key={`${watch}-${flow.direction}-${flow.kind}-${flow.source}-${index}`}
              >
                <FlowLine flow={flow} watch={watch} />
              </li>
            ))}
          </ul>
        )}
      </section>
      <section>
        <h4>{t("debug.history")}</h4>
        {phases.length === 0 ? (
          <p>{t("debug.noHistory")}</p>
        ) : (
          <ul className="connection-log">
            {phases.map((phase) => (
              <li key={`${phase.at}-${phase.phase}`}>
                <span>{formatClock(phase.at)}</span>
                <span>
                  {t("debug.phaseLine", {
                    phase: t(PHASE_LABEL[phase.phase]),
                    send: formatBps(phase.audioSendBps),
                    recv: formatBps(phase.audioRecvBps),
                    video: formatBps(phase.videoSendBps),
                  })}
                </span>
              </li>
            ))}
          </ul>
        )}
        {samples.length > 0 ? (
          <div className="connection-samples">
            <table>
              <thead>
                <tr>
                  <th scope="col">{t("debug.time")}</th>
                  <th scope="col">{t("debug.phase")}</th>
                  <th scope="col">{t("debug.voiceSent")}</th>
                  <th scope="col">{t("debug.voiceReceived")}</th>
                  <th scope="col">{t("debug.ownVideo")}</th>
                </tr>
              </thead>
              <tbody>
                {samples.map((sample, index) => (
                  <tr key={`${sample.at}-${index}`}>
                    <td>{formatClock(sample.at)}</td>
                    <td>{t(PHASE_LABEL[sample.phase])}</td>
                    <td>{formatBps(sum(sample.voice, "audio", "send"))}</td>
                    <td>{formatBps(sum(sample.voice, "audio", "recv"))}</td>
                    <td>{formatBps(sum(sample.voice, "video", "send"))}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : null}
      </section>
      <section>
        <h4>{t("debug.events")}</h4>
        {events.length === 0 ? (
          <p>{t("debug.noEvents")}</p>
        ) : (
          <ul className="connection-log">
            {events.slice(-8).map((event, index) => (
              <li key={`${event.at}-${event.kind}-${event.detail}-${index}`}>
                <span>{formatClock(event.at)}</span>
                <span>
                  {eventLabel(t, event.kind)} ·{" "}
                  {event.connection === "voice"
                    ? t("source.voice")
                    : t("source.watch")}{" "}
                  · {event.detail}
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function VideoFacts({ video }: { video: VideoChoice }) {
  const t = useT(diagnostics);
  const encoders = video.encoders;
  return (
    <dl className="connection-facts">
      <div className="is-wide">
        <dt>{t("debug.roomCodecs")}</dt>
        <dd>
          {video.roomCodecs
            ? video.roomCodecs
                .map((codec) => codec.replace("video/", ""))
                .join(", ")
            : "–"}
        </dd>
      </div>
      <div>
        <dt>{t("debug.av1Hardware")}</dt>
        <dd>{yesNo(t, encoders?.av1)}</dd>
      </div>
      <div>
        <dt>{t("debug.h264Hardware")}</dt>
        <dd>{yesNo(t, encoders?.h264)}</dd>
      </div>
      <div>
        <dt>{t("debug.vp9Layers")}</dt>
        <dd>{yesNo(t, encoders?.vp9Svc)}</dd>
      </div>
      <div>
        <dt>{t("debug.av1Receive")}</dt>
        <dd>{yesNo(t, video.decodesAv1)}</dd>
      </div>
    </dl>
  );
}

function Transport({
  title,
  snapshot,
  live,
}: {
  title: string;
  snapshot: ConnectionSnapshot | null;
  live: boolean;
}) {
  const t = useT(diagnostics);
  if (!snapshot) return null;
  const { path, rttMs, availableOutgoingBps, availableIncomingBps } =
    snapshot.transport;
  return (
    <div className="is-wide">
      <dt>{title}</dt>
      <dd>
        {t("transport.line", {
          path:
            path === "direct"
              ? t("transport.direct")
              : path === "turn"
                ? "TURN"
                : "–",
          rtt: known(formatMs(rttMs)),
          up: known(formatBps(availableOutgoingBps)),
          down: known(formatBps(availableIncomingBps)),
        })}
        {live ? "" : ` · ${t("flows.lastMeasurement")}`}
      </dd>
    </div>
  );
}

function FlowLine({ flow, watch }: { flow: FlowStats; watch: boolean }) {
  const t = useT(diagnostics);
  const direction =
    flow.direction === "send" ? t("line.send") : t("line.receive");
  const source = watch ? t("source.watch") : t(SOURCE_LABEL[flow.source]);
  const dot = (parts: (string | null)[]) =>
    parts.filter((part) => part !== null).join(" · ");
  const notReported = t("line.notReported");
  return (
    <>
      <strong>
        {flow.kind === "video" && !watch
          ? t("line.video", { name: source })
          : source}{" "}
        · {direction}
      </strong>
      <span>
        {dot([
          t("line.codec", { codec: flow.codec ?? unknownValue() }),
          t("line.bitrate", { bitrate: formatBps(flow.measuredBitrateBps) }),
          flow.configuredMaxBitrateBps !== null
            ? t("line.cap", { cap: formatBps(flow.configuredMaxBitrateBps) })
            : flow.direction === "send"
              ? t("line.noCap")
              : null,
        ])}
      </span>
      <span>
        {dot([
          flow.packetsLost !== null
            ? t("line.lossPackets", {
                loss: formatRatio(flow.packetLoss),
                packets: formatCount(flow.packetsLost),
              })
            : t("line.loss", { loss: formatRatio(flow.packetLoss) }),
          t("line.jitter", { jitter: formatMs(flow.jitterMs) }),
          t("line.rtt", { rtt: formatMs(flow.rttMs) }),
        ])}
      </span>
      {flow.direction === "send" ? (
        <span>
          {dot([
            t("line.senderPriority", {
              priority: flow.senderPriority ?? notReported,
            }),
            t("line.networkPriority", {
              priority: flow.senderNetworkPriority ?? notReported,
            }),
          ])}
        </span>
      ) : null}
      {flow.kind === "audio" && flow.direction === "recv" ? (
        <span>
          {t("line.concealed", {
            value:
              flow.concealedRatio === null ||
              flow.concealedSamples === null ||
              flow.totalSamplesReceived === null
                ? unknownValue()
                : `${formatRatio(flow.concealedRatio)} (${formatCount(flow.concealedSamples)} / ${formatCount(flow.totalSamplesReceived)})`,
          })}
        </span>
      ) : null}
      {flow.kind === "video" ? (
        <span>
          {dot([
            flow.width !== null && flow.height !== null
              ? `${flow.width}×${flow.height}`
              : t("line.resolutionUnknown"),
            flow.fps !== null
              ? `${formatCount(flow.fps)} FPS`
              : t("line.fpsUnknown"),
            flow.configuredMaxFps !== null
              ? t("line.fpsCap", { fps: flow.configuredMaxFps })
              : null,
            t("line.qualityLimit", {
              limit: formatQualityLimit(flow.qualityLimitationReason),
            }),
          ])}
        </span>
      ) : null}
      {flow.encoder !== null ? (
        <span>
          {dot([
            t("line.encoder", { encoder: flow.encoder }),
            flow.encoderHardware === null
              ? null
              : flow.encoderHardware
                ? t("line.hardware")
                : t("line.software"),
          ])}
        </span>
      ) : null}
    </>
  );
}

function sum(
  snapshot: ConnectionSnapshot | null,
  kind: "audio" | "video",
  direction: "send" | "recv",
): number | null {
  const flows =
    snapshot?.flows.filter(
      (flow) => flow.kind === kind && flow.direction === direction,
    ) ?? [];
  if (flows.length === 0) return null;
  if (flows.some((flow) => flow.measuredBitrateBps === null)) return null;
  return flows.reduce(
    (total, flow) => total + (flow.measuredBitrateBps ?? 0),
    0,
  );
}

function eventLabel(t: T, kind: string): string {
  switch (kind) {
    case "stream-start":
      return t("event.streamStart");
    case "stream-stop":
      return t("event.streamStop");
    case "device-change":
      return t("event.deviceChange");
    case "sdp-error":
      return t("event.sdpError");
    case "ice-error":
      return t("event.iceError");
    case "recovery":
      return t("event.recovery");
    default:
      return kind;
  }
}

const diagnosticText = () => JSON.stringify(buildDiagnosticExport(), null, 2);

function downloadDiagnostics(): void {
  const payload = buildDiagnosticExport();
  const blob = new Blob([JSON.stringify(payload, null, 2)], {
    type: "application/json",
  });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = `gelabber-diagnose-${payload.exportedAt.replace(/[:.]/g, "-")}.json`;
  link.click();
  URL.revokeObjectURL(url);
}
