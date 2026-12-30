// The call bar's "Live": a press starts one, the browser asks for the
// screen or window. The angle beside it has the sound and the quality.
// While live the button opens the same menu, with who watches, another
// source and the way to end it. One button in every state, so focus stays on
// it when a Live starts or ends.
//
// It is there only where this client can capture (capabilities.ts). On a
// phone, whose browser shares no screen, it says so instead (GEL-352).

import { useEffect, useRef, useState, type RefObject } from "react";

import { useUserId } from "../auth/scope.ts";
import {
  ChevronIcon,
  EyeIcon,
  GearIcon,
  LiveIcon,
  ScreenIcon,
  SpeakerIcon,
  StopIcon,
} from "../components/Icons.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { useTooltip } from "../components/ui/Tooltip.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { formatNumber } from "../i18n/format.ts";
import { useInstallation } from "../pwa/install.ts";
import type { ServerDetail } from "../servers/types.ts";
import { openLivePanel, useLivePanel } from "./callBar.ts";
import {
  CallMenu,
  CallMenuBack,
  CallMenuItem,
  CallMenuSwitch,
} from "./callMenu.tsx";
import { useCapabilities } from "./capabilities.ts";
import { LiveQuality } from "./LiveQuality.tsx";
import { switchLiveSource } from "./liveSource.ts";
import { WatcherLists } from "./LiveWatchers.tsx";
import { LiveSending } from "./PictureStats.tsx";
import { renewLiveSeat, toggleShare, useVoice } from "./session.ts";
import {
  sharesSourceAudio,
  sourceAudioChoice,
  useCallShortcut,
  useMediaSettings,
} from "./settings.ts";
import {
  useLiveWatchers,
  watchersTitle,
  type LiveWatcherList,
} from "./useLiveWatchers.ts";
import type { LiveSeat } from "./voiceStore.ts";
import "./room.css";

const BUTTON = "voice-control voice-control-compact";

/** Why going live is not on offer now, if it is not: the right is missing,
 * or it came after the seat was taken (GEL-234). */
export function liveUnavailable(
  canLive: boolean,
  seat: LiveSeat,
): string | null {
  if (!canLive) return translate(voice, "live.notAllowed");
  if (seat === "ready") return null;
  return translate(
    voice,
    seat === "renewing" ? "live.rejoining" : "live.rejoinNeeded",
  );
}

export function LiveControl({
  canLive = false,
  server,
}: {
  /** This server lets the user go live (`go_live`). */
  canLive?: boolean;
  /** The call's server: the watchers by name. */
  server?: ServerDetail;
}) {
  const t = useT(voice);
  const live = useVoice((s) => s.sharing);
  const seat = useVoice((s) => s.liveSeat);
  const serverId = useVoice((s) => s.serverId) ?? "";
  const channelId = useVoice((s) => s.channelId) ?? "";
  const capable = useCapabilities();
  const securePhone = useInstallation((s) => s.mobile && s.secure);
  const keys = useCallShortcut("live");
  const open = useLivePanel((s) => s.open);
  const close = () => openLivePanel(false);
  // A Live that starts or ends elsewhere (the browser's own stop) closes
  // the menu: the other state has a different one. So does the call's end.
  useEffect(() => () => openLivePanel(false), [live]);
  const button = useRef<HTMLButtonElement>(null);
  const angle = useRef<HTMLButtonElement>(null);
  const list = useLiveWatchers({
    serverId,
    channelId,
    owner: useUserId(),
    members: server?.members,
  });
  const count = list.watching.length;
  const reason = live ? null : liveUnavailable(canLive, seat);
  // A press has nothing to start then: it opens the menu, as the angle does.
  const opensMenu = live || reason !== null;
  const tip = useTooltip({
    label: live
      ? t("live.youAreLiveWatchers", { watchers: watchersTitle(t, count) })
      : t("live.goLive"),
    detail: live ? null : (reason ?? keys?.text),
    disabled: open,
  });
  const angleTip = useTooltip({ label: t("live.settings"), disabled: open });
  if (!live && !capable.screen)
    return securePhone ? <LiveNeedsComputer /> : null;
  const toggleMenu = () => openLivePanel(!open);
  return (
    <span
      className={`voice-control-split${live ? " voice-control-live" : ""}`}
      data-part="live"
    >
      <button
        {...tip.trigger}
        ref={button}
        type="button"
        aria-pressed={live}
        aria-label={t("live.goLive")}
        aria-haspopup={opensMenu ? "dialog" : undefined}
        aria-expanded={opensMenu ? open : undefined}
        aria-description={reason ?? undefined}
        aria-keyshortcuts={keys?.aria}
        onClick={opensMenu ? toggleMenu : () => toggleShare()}
        className={`${BUTTON}${reason ? " opacity-50" : ""}`}
      >
        <LiveIcon size={17} />
        <span className="voice-control-text">{t("live.badge")}</span>
        {live ? (
          <span className="voice-control-watchers">
            <EyeIcon size={15} />
            {formatNumber(count)}
          </span>
        ) : null}
        {opensMenu ? (
          <ChevronIcon size={12} className="voice-control-caret" />
        ) : null}
      </button>
      {tip.tooltip}
      {opensMenu ? null : (
        <>
          <button
            {...angleTip.trigger}
            ref={angle}
            type="button"
            aria-label={t("live.settings")}
            aria-haspopup="dialog"
            aria-expanded={open}
            onClick={toggleMenu}
            className={`${BUTTON} voice-control-more`}
          >
            <ChevronIcon size={12} className="voice-control-caret" />
          </button>
          {angleTip.tooltip}
        </>
      )}
      <LivePopover
        open={open}
        onClose={close}
        anchor={opensMenu ? button : angle}
        canLive={canLive}
        list={list}
      />
    </span>
  );
}

type Level = "first" | "quality" | "watchers";

function LivePopover({
  open,
  onClose,
  anchor,
  canLive,
  list,
}: {
  open: boolean;
  onClose: () => void;
  anchor: RefObject<HTMLElement | null>;
  canLive: boolean;
  list: LiveWatcherList;
}) {
  const t = useT(voice);
  const [level, setLevel] = useState<Level>("first");
  const [from, setFrom] = useState<Level>("first");
  const [seen, setSeen] = useState(open);
  // Opened again it starts at the first level.
  if (seen !== open) {
    setSeen(open);
    if (open) {
      setLevel("first");
      setFrom("first");
    }
  }
  const back = () => {
    setFrom(level);
    setLevel("first");
  };
  return (
    <Popover
      open={open}
      onClose={onClose}
      anchor={anchor}
      label={t("live.settings")}
      placement="top-end"
      className="voice-call-popover voice-live-menu"
      onEscape={() => {
        if (level === "first") return false;
        back();
        return true;
      }}
    >
      {level === "quality" ? (
        <QualityLevel watchers={list.watching.length} onBack={back} />
      ) : level === "watchers" ? (
        <>
          <CallMenuBack
            label={watchersTitle(t, list.watching.length)}
            onBack={back}
          />
          <WatcherLists list={list} />
        </>
      ) : (
        <LiveMenuItems
          canLive={canLive}
          watchers={list.watching.length}
          from={from}
          onLevel={setLevel}
          onDone={onClose}
        />
      )}
    </Popover>
  );
}

export function LiveMenuItems({
  canLive,
  watchers,
  from = "first",
  onLevel,
  onDone,
}: {
  canLive: boolean;
  watchers: number;
  /** The level the user came back from: its entry has the focus. */
  from?: Level;
  onLevel: (level: Level) => void;
  onDone: () => void;
}) {
  const t = useT(voice);
  const tq = useT(voiceSettings);
  const live = useVoice((s) => s.sharing);
  const sourceRuns = useVoice((s) => Boolean(s.localScreen));
  const seat = useVoice((s) => s.liveSeat);
  const reason = live ? null : liveUnavailable(canLive, seat);
  const capable = useCapabilities();
  const patch = useMediaSettings((s) => s.patch);
  const sound = sharesSourceAudio({
    sourceAudioShare: useMediaSettings((s) => s.sourceAudioShare),
  });
  return (
    <CallMenu label={t("live.settings")}>
      {reason ? (
        <>
          <p className="voice-menu-reason">{reason}</p>
          {canLive && seat === "outdated" ? (
            <CallMenuItem
              icon={<LiveIcon size={16} />}
              label={t("live.rejoin")}
              onSelect={renewLiveSeat}
            />
          ) : null}
          <hr className="shell-menu-separator" />
        </>
      ) : null}
      {live ? (
        <CallMenuItem
          icon={<EyeIcon size={16} />}
          label={watchersTitle(t, watchers)}
          onward
          autoFocus={from === "watchers"}
          onSelect={() => onLevel("watchers")}
        />
      ) : null}
      {capable.appAudio ? (
        <CallMenuSwitch
          icon={<SpeakerIcon size={16} />}
          label={t("live.shareSound")}
          on={sound}
          onChange={(on) => patch({ sourceAudioShare: sourceAudioChoice(on) })}
        />
      ) : null}
      <CallMenuItem
        icon={<GearIcon size={16} />}
        label={tq("quality.label")}
        onward
        autoFocus={from === "quality"}
        onSelect={() => onLevel("quality")}
      />
      {live ? (
        <>
          {capable.screen && sourceRuns ? (
            <CallMenuItem
              icon={<ScreenIcon size={16} />}
              label={t("live.switchSource")}
              onSelect={() => {
                onDone();
                void switchLiveSource();
              }}
            />
          ) : null}
          <hr className="shell-menu-separator" />
          <CallMenuItem
            icon={<StopIcon size={16} />}
            label={t("live.end")}
            danger
            onSelect={() => {
              onDone();
              toggleShare();
            }}
          />
        </>
      ) : null}
    </CallMenu>
  );
}

function QualityLevel({
  watchers,
  onBack,
}: {
  watchers: number;
  onBack: () => void;
}) {
  const t = useT(voice);
  const tq = useT(voiceSettings);
  const live = useVoice((s) => s.sharing);
  const sharp = useMediaSettings((s) => s.screenMode) === "sharp";
  const patch = useMediaSettings((s) => s.patch);
  return (
    <div role="group" aria-label={tq("quality.label")}>
      <CallMenuBack plain label={tq("quality.label")} onBack={onBack} />
      <div className="voice-live-quality">
        <LiveQuality />
        {live ? <LiveSending watchers={watchers} /> : null}
      </div>
      <CallMenuSwitch
        role="switch"
        label={t("live.keepSharp")}
        on={sharp}
        onChange={(on) => patch({ screenMode: on ? "sharp" : "smooth" })}
      />
    </div>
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
