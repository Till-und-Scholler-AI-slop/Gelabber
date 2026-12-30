import { Link } from "@tanstack/react-router";
import { useLayoutEffect, useRef, useState, type RefObject } from "react";

import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { diagnostics } from "../i18n/catalogs/diagnostics.ts";
import { formatNumber } from "../i18n/format.ts";
import { pageZoom } from "../interface/zoom.ts";
import { can } from "../servers/permissions.ts";
import { isDmTopic } from "../messages/notify.ts";
import {
  dismissLostCall,
  leaveVoice,
  retryMicrophone,
  retryPlayback,
  useVoice,
  type VoiceState,
} from "../voice/session.ts";
import { retryCall } from "../voice/joinChannel.ts";
import { hasActiveMedia } from "../voice/voiceStore.ts";
import { HoldToTalk, VoiceControls } from "./VoiceControls.tsx";
import {
  CloseIcon,
  GearIcon,
  HangUpIcon,
  InfoIcon,
  SignalIcon,
  WarningIcon,
} from "./Icons.tsx";
import { Button } from "./ui/Button.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import { Popover } from "./ui/Popover.tsx";
import { useTooltip } from "./ui/Tooltip.tsx";
import { useLastOpen, usePresence } from "./ui/usePresence.ts";
import { useMediaQuery } from "./useMediaQuery.ts";
import { useCapabilities } from "../voice/capabilities.ts";
import { useCallPlace } from "../voice/callPlace.ts";
import { CallScreenButton } from "../voice/CallScreen.tsx";
import { useCallShortcuts } from "../voice/callShortcuts.ts";
import { CallBubble } from "../voice/CallBubble.tsx";
import { CallMenuBack, CallMenuItem } from "../voice/callMenu.tsx";
import { directionTotal } from "../voice/connectionSummary.ts";
import {
  callQuality,
  callQualitySummary,
  formatBps,
  useVoiceDiagnostics,
} from "../voice/diagnostics.ts";
import { usePushToTalk } from "../voice/pushToTalk.ts";
import type { ServerDetail } from "../servers/types.ts";
import { lostCallDiagnosable } from "../voice/media.ts";
import { useOpenMediaSettings } from "../voice/mediaSettingsLink.ts";
import {
  sharesSourceAudio,
  useCallShortcut,
  useMediaSettings,
} from "../voice/settings.ts";
import { stopLocalSourceAudio } from "../voice/localSourceAudio.ts";
import {
  CARRIES_CALL,
  callAnnouncement,
  dockNotices,
  fromKeyboard,
  openCallSettings,
  useCallSettings,
  useLivePanel,
  type CallMoment,
} from "../voice/callBar.ts";
import { closeLiveHint, OWN_LIVE } from "../voice/liveCauses.ts";
import { dismissSilentMic, useSilentMic } from "../voice/silentMic.ts";
import { InServer } from "../people/InServer.tsx";
import "../voice/room.css";

/** Active sessions stay controllable independently of the currently open
 * route: one bar at the bottom edge, after the sidebar on wide workspaces
 * and across the screen on phones and pages without a sidebar. */
export function VoiceSessionControls() {
  const t = useT(texts);
  const tc = useT(common);
  const dockRef = useRef<HTMLElement>(null);
  const session = useVoice();
  const sourceAudioShare = useMediaSettings((s) => s.sourceAudioShare);
  const capable = useCapabilities();
  const pushToTalk = usePushToTalk((s) => s.active);
  // The words at the bar: until put away (the microphone keeps its mark).
  const silentMic = useSilentMic((s) => s.silent && !s.dismissed);
  // "Mikrofon sendet wieder", for a few seconds after the notice.
  const micBack = useSilentMic((s) => s.back);
  const touch = useMediaQuery("(pointer: coarse)");
  const settingsOpen = useCallSettings((s) => s.open);
  const liveMenuOpen = useLivePanel((s) => s.open);
  const micProblem = session.mic === "denied" || session.mic === "unavailable";
  // Put away it stays so until the microphone works again.
  const [problemSeen, setProblemSeen] = useState(false);
  if (problemSeen && !micProblem) setProblemSeen(false);
  const visible = hasActiveMedia(session);
  // Leaving, the bar slides away as it was, not emptied by the leave.
  const [voice] = useLastOpen(visible, [session] as const);
  const presence = usePresence(visible, dockRef);
  // The running call's own rights, as the API sent them: a role preview
  // of the server leaves the call as it is (GEL-110).
  const server = useCallPlace(voice.serverId, voice.channelId);
  const [dismissed, setDismissed] = useState<ReadonlySet<string>>(new Set());
  useCallShortcuts(session.status === "joined");
  const lost = voice.status !== "joined" ? voice.lostCall : null;
  // Before the first paint: the user panel beside the bar takes its height
  // (index.css), and would show the 64px default for a frame. Rounded up,
  // but not for a zoom's float noise (56.0001px stays 56px).
  useLayoutEffect(() => {
    const dock = dockRef.current;
    if (!visible || !dock) return;
    const update = () =>
      document.documentElement.style.setProperty(
        "--lr-media-space",
        `${Math.ceil(dock.getBoundingClientRect().height / pageZoom(dock) - 0.01)}px`,
      );
    update();
    const observer = new ResizeObserver(update);
    observer.observe(dock);
    return () => {
      observer.disconnect();
      document.documentElement.style.removeProperty("--lr-media-space");
    };
  }, [visible]);
  const joined =
    voice.status === "joined" && voice.serverId && voice.channelId
      ? { serverId: voice.serverId, channelId: voice.channelId }
      : null;
  const notices = dockNotices(voice, {
    sharesSound:
      joined !== null &&
      capable.appAudio &&
      sharesSourceAudio({ sourceAudioShare }),
  });
  // A dismissed notice that went away may come back with the next share; the
  // one about the call's sound not before the next Live.
  const current = new Set(notices.map((notice) => notice.key));
  const stays = (key: string) =>
    current.has(key) ||
    (voice.localScreen !== null && key.startsWith(`${CARRIES_CALL}:`));
  if (![...dismissed].every(stays))
    setDismissed(new Set([...dismissed].filter(stays)));
  const announcement = (
    <CallAnnouncement
      voice={session}
      micSilent={silentMic && session.status === "joined"}
      micBack={micBack && session.status === "joined"}
    />
  );
  if (!presence.mounted) return announcement;

  const notice = notices.find((candidate) => !dismissed.has(candidate.key));

  /** One at a time, the most important first. */
  const bubble = () => {
    if (voice.playbackBlocked && !voice.deafened)
      return (
        <CallBubble
          bar={dockRef}
          part="headset"
          text={t("dock.playbackBlocked")}
          action={
            <Button size="sm" variant="primary" onClick={() => retryPlayback()}>
              {t("dock.startPlayback")}
            </Button>
          }
        />
      );
    if (!joined) return null;
    // The microphone's own menu says the same while it is open.
    if (settingsOpen !== "microphone") {
      if (micProblem && !problemSeen)
        return (
          <CallBubble
            bar={dockRef}
            part="microphone"
            text={voice.mic === "denied" ? t("mic.blocked") : t("mic.notFound")}
            action={
              <Button size="sm" onClick={() => retryMicrophone()}>
                {tc("tryAgain")}
              </Button>
            }
            onClose={() => setProblemSeen(true)}
          />
        );
      if (silentMic) return <SilentMicBubble bar={dockRef} />;
      if (micBack)
        return (
          <CallBubble
            bar={dockRef}
            part="microphone"
            text={t("notice.micBack")}
            good
          />
        );
    }
    if (!notice || liveMenuOpen) return null;
    return (
      <CallBubble
        bar={dockRef}
        part="live"
        text={notice.text}
        action={
          notice.id === CARRIES_CALL ? (
            <Button size="sm" onClick={() => stopLocalSourceAudio("off")}>
              {t("notice.soundOff")}
            </Button>
          ) : null
        }
        onClose={() => {
          setDismissed((previous) => new Set(previous).add(notice.key));
          // The picture may show its next hint now (GEL-226).
          if (notice.id === CARRIES_CALL) closeLiveHint(OWN_LIVE, "sound");
        }}
      />
    );
  };

  return (
    <>
      {announcement}
      <section
        ref={dockRef}
        aria-label={t("dock.label")}
        data-state={presence.state}
        inert={!visible}
        className="voice-session-dock"
      >
        {joined ? (
          <div
            className={`voice-session-call${voice.connection === "failed" ? " is-failed" : ""}`}
          >
            <CallStatus voice={voice} server={server} joined={joined} />
            {/* The call's server names its people, wherever the user is. */}
            <InServer server={server ?? NO_SERVER}>
              <CallScreenButton
                server={server}
                serverId={joined.serverId}
                channelId={joined.channelId}
              />
            </InServer>
            <VoiceControls canLive={can(server, "go_live")} server={server} />
            <LeaveButton />
          </div>
        ) : null}
        {lost ? (
          <div className="voice-session-call voice-session-lost">
            <div className="voice-session-head" data-connection="failed">
              <WarningIcon size={16} className="voice-session-signal" />
              <span className="voice-session-link">
                <strong>{t("call.lost")}</strong>
                <span>{lost.channelName}</span>
              </span>
            </div>
            {lostCallDiagnosable(lost.cause) ? <LostCallDetails /> : null}
            <Button
              onClick={() =>
                retryCall({
                  serverId: lost.serverId,
                  channelId: lost.channelId,
                  channelName: lost.channelName,
                })
              }
            >
              {tc("tryAgain")}
            </Button>
            <IconButton
              label={tc("close")}
              icon={<CloseIcon size={16} />}
              onClick={() => dismissLostCall()}
            />
          </div>
        ) : null}
        {joined && pushToTalk && touch ? <HoldToTalk /> : null}
      </section>
      {visible ? bubble() : null}
    </>
  );
}

/** The microphone is open and delivers nothing (silentMic.ts): said before
 * anything about a Live's sound, with the way to another microphone. It
 * goes with the first signal; closed it stays away until a signal comes or
 * the device changes, while the button keeps the mark until a signal
 * comes. */
export function SilentMicBubble({
  bar,
}: {
  bar: RefObject<HTMLElement | null>;
}) {
  const t = useT(texts);
  return (
    <CallBubble
      bar={bar}
      part="microphone"
      text={t("notice.nobodyHears")}
      action={
        <Button
          size="sm"
          onClick={(event) =>
            openCallSettings("microphone", fromKeyboard(event))
          }
        >
          {t("mic.choose")}
        </Button>
      }
      onClose={() => dismissSilentMic()}
    />
  );
}

/** What changed about the call, said once to a screen reader: a region
 * that is always there, so the end of a call is heard too. The notice of a
 * silent microphone is said here as well: a status inserted together with
 * its words is often not read out, and so is its "Mikrofon sendet
 * wieder". */
export function CallAnnouncement({
  voice,
  micSilent,
  micBack = false,
}: {
  voice: VoiceState;
  micSilent: boolean;
  /** The microphone sends again after that notice. */
  micBack?: boolean;
}) {
  const t = useT(texts);
  const [seen, setSeen] = useState<CallMoment>(voice);
  const [silentSeen, setSilentSeen] = useState(micSilent);
  const [backSeen, setBackSeen] = useState(micBack);
  const [message, setMessage] = useState("");
  if (
    seen.status !== voice.status ||
    seen.connection !== voice.connection ||
    seen.channelName !== voice.channelName
  ) {
    setSeen(voice);
    const next = callAnnouncement(seen, voice);
    if (next) setMessage(next);
  }
  if (silentSeen !== micSilent) {
    setSilentSeen(micSilent);
    if (micSilent) setMessage(t("notice.micSilent"));
  }
  if (backSeen !== micBack) {
    setBackSeen(micBack);
    if (micBack) setMessage(t("notice.micBack"));
  }
  return (
    <p role="status" className="sr-only">
      {message}
    </p>
  );
}

/** Where the call is, a link back to the channel or the conversation, beside
 * bars that only speak up when the connection is weak. A word stands before
 * it while the call does not carry. */
function CallStatus({
  voice,
  server,
  joined,
}: {
  voice: VoiceState;
  server: ServerDetail | undefined;
  joined: { serverId: string; channelId: string };
}) {
  const t = useT(texts);
  const tc = useT(common);
  const channel = voice.channelName ?? t("call.voiceChannel");
  const conversation = isDmTopic(joined.serverId, joined.channelId);
  const name = conversation && server?.name ? server.name : channel;
  const state =
    voice.connection === "connected"
      ? t("call.connected")
      : voice.connection === "reconnecting"
        ? t("call.reconnecting")
        : voice.connection === "failed"
          ? t("call.lost")
          : t("call.connecting");
  const link = {
    className: "voice-session-link",
    "aria-label": `${state}: ${name}`,
    children: (
      <>
        {voice.connection === "connected" ? null : <strong>{state}</strong>}
        <span>{name}</span>
      </>
    ),
  };
  return (
    <div className="voice-session-head" data-connection={voice.connection}>
      <ConnectionButton connection={voice.connection} state={state} />
      {conversation ? (
        <Link
          to="/d/$channelId"
          params={{ channelId: joined.channelId }}
          {...link}
        />
      ) : (
        <Link to="/s/$serverId/c/$channelId" params={joined} {...link} />
      )}
      {voice.connection === "failed" ? (
        <Button
          onClick={() =>
            retryCall({
              serverId: joined.serverId,
              channelId: joined.channelId,
              channelName: channel,
            })
          }
        >
          {tc("tryAgain")}
        </Button>
      ) : null}
    </div>
  );
}

/** One to four bars from the latest measurement, or the state's icon before
 * it connects; pressing it shows the connection. */
function ConnectionButton({
  connection,
  state,
}: {
  connection: VoiceState["connection"];
  state: string;
}) {
  const t = useT(texts);
  const sample = useVoiceDiagnostics((s) => s.latest?.voice ?? null);
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  // The last sample speaks only for a live connection: otherwise the button
  // says the state it shows.
  const quality = connection === "connected" ? callQuality(sample) : null;
  const label =
    connection !== "connected"
      ? state
      : quality
        ? callQualitySummary(quality)
        : t("quality.measuring");
  const tip = useTooltip({ label, disabled: open });
  return (
    <>
      <button
        {...tip.trigger}
        ref={anchor}
        type="button"
        className="voice-session-status"
        aria-label={t("quality.showDetails", { summary: label })}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        {connection === "connected" ? (
          <QualityBars level={quality?.level ?? 0} />
        ) : connection === "failed" ? (
          <WarningIcon size={16} className="voice-session-signal" />
        ) : (
          <SignalIcon size={16} className="voice-session-signal" />
        )}
      </button>
      {tip.tooltip}
      <ConnectionPopover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
      />
    </>
  );
}

function QualityBars({ level }: { level: number }) {
  return (
    <span className="voice-quality-bars" data-level={level} aria-hidden="true">
      {[1, 2, 3, 4].map((bar) => (
        <span key={bar} />
      ))}
    </span>
  );
}

/** The connection in one sentence; its figures one level further. */
function ConnectionPopover({
  open,
  onClose,
  anchor,
}: {
  open: boolean;
  onClose: () => void;
  anchor: RefObject<HTMLElement | null>;
}) {
  const t = useT(texts);
  const [details, setDetails] = useState(false);
  const [seen, setSeen] = useState(open);
  // Opened again it starts with the sentence.
  if (seen !== open) {
    setSeen(open);
    if (open) setDetails(false);
  }
  const td = useT(diagnostics);
  const sample = useVoiceDiagnostics((s) => s.latest?.voice ?? null);
  const quality = callQuality(sample);
  return (
    <Popover
      open={open}
      onClose={onClose}
      anchor={anchor}
      label={t("quality.popoverLabel")}
      placement="top-start"
      className="voice-call-popover voice-connection-popover"
      onEscape={() => {
        if (details) setDetails(false);
        return details;
      }}
    >
      {details ? (
        <ConnectionDetails onBack={() => setDetails(false)} onDone={onClose} />
      ) : (
        <>
          <p className="voice-connection-sentence">
            <QualityBars level={quality?.level ?? 0} />
            <span>
              {quality
                ? td("status.verdict", { label: quality.label })
                : td("status.measuring")}
            </span>
          </p>
          <CallMenuItem
            plain
            icon={<InfoIcon size={16} />}
            label={t("quality.allDetails")}
            onward
            autoFocus
            onSelect={() => setDetails(true)}
          />
        </>
      )}
    </Popover>
  );
}

/** The figures; one that is not measured yet keeps its place. */
export function ConnectionDetails({
  onBack,
  onDone,
}: {
  onBack: () => void;
  onDone: () => void;
}) {
  const t = useT(texts);
  const td = useT(diagnostics);
  const sample = useVoiceDiagnostics((s) => s.latest?.voice ?? null);
  const watch = useVoiceDiagnostics((s) => s.latest?.watch ?? null);
  const openSettings = useOpenMediaSettings();
  const quality = callQuality(sample);
  const sent = directionTotal([sample], "send");
  const received = directionTotal([sample, watch], "recv");
  const rows: [string, string | null][] = [
    [
      td("status.ping"),
      quality?.rttMs == null ? null : `${Math.round(quality.rttMs)} ms`,
    ],
    [
      td("status.packetLoss"),
      quality?.loss == null
        ? null
        : `${formatNumber(quality.loss * 100, {
            minimumFractionDigits: 1,
            maximumFractionDigits: 1,
          })}${td("status.percentUnit")}`,
    ],
    [t("quality.sending"), sent === null ? null : formatBps(sent)],
    [t("quality.receiving"), received === null ? null : formatBps(received)],
    [
      td("status.connected"),
      quality?.path
        ? td(
            quality.path === "direct"
              ? "status.pathDirect"
              : "status.pathRelay",
          )
        : null,
    ],
  ];
  return (
    <>
      <CallMenuBack plain label={t("quality.allDetails")} onBack={onBack} />
      <dl className="voice-connection-figures">
        {rows.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd data-empty={value === null || undefined}>{value}</dd>
          </div>
        ))}
      </dl>
      <hr className="shell-menu-separator" />
      <CallMenuItem
        plain
        icon={<GearIcon size={16} />}
        label={t("quality.settings")}
        onSelect={() => {
          onDone();
          openSettings("diagnostics");
        }}
      />
    </>
  );
}

/** A call lost to the server or the network path: the diagnostics say
 * more (GEL-237). */
function LostCallDetails() {
  const t = useT(texts);
  const openSettings = useOpenMediaSettings();
  return (
    <Button variant="ghost" onClick={() => openSettings("diagnostics")}>
      {t("quality.allDetails")}
    </Button>
  );
}

/** A call's server not loaded yet: nobody's nickname. */
const NO_SERVER = { members: [] };

function LeaveButton() {
  const t = useT(texts);
  const keys = useCallShortcut("leave");
  const tip = useTooltip({ label: t("call.leave"), detail: keys?.text });
  return (
    <>
      <button
        {...tip.trigger}
        type="button"
        onClick={() => leaveVoice()}
        aria-label={t("call.leave")}
        aria-keyshortcuts={keys?.aria}
        className="voice-control voice-control-compact voice-control-leave"
      >
        <HangUpIcon size={18} />
        <span className="voice-control-text">{t("call.leave")}</span>
      </button>
      {tip.tooltip}
    </>
  );
}
