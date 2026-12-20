import { useId } from "react";

import { useT, type TFunction } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import {
  formatBps,
  usePictureStats,
  type PictureStats,
} from "./diagnostics.ts";
import { useMediaSettings } from "./settings.ts";

type T = TFunction<typeof voice.de>;

function frameParts(t: T, { width, height, fps }: PictureStats): string[] {
  return [
    width && height ? `${width}×${height}` : null,
    fps === null ? null : t("stats.fps", { fps: Math.round(fps) }),
  ].filter((part) => part !== null);
}

function statsParts(t: T, stats: PictureStats): string[] {
  return [
    ...frameParts(t, stats),
    stats.codec,
    stats.bitrateBps === null ? null : formatBps(stats.bitrateBps),
  ].filter((part) => part !== null);
}

export function PictureStatsLine({
  picture,
  wide,
}: {
  picture: string | undefined;
  wide: boolean;
}) {
  const t = useT(voice);
  const stats = usePictureStats(picture);
  const parts = stats ? statsParts(t, stats) : [];
  return (
    <p className="voice-video-stats" data-narrow={!wide || undefined}>
      <span className="sr-only">{t("stats.label")}: </span>
      {parts.length > 0 ? parts.join(" · ") : t("stats.measuring")}
    </p>
  );
}

export function PictureStatsSwitch() {
  const t = useT(voice);
  const on = useMediaSettings((s) => s.pictureStats);
  const patch = useMediaSettings((s) => s.patch);
  const hintId = useId();
  return (
    <button
      type="button"
      role="switch"
      aria-label={t("stats.label")}
      aria-checked={on}
      aria-describedby={hintId}
      onClick={() => patch({ pictureStats: !on })}
      className="voice-menu-item voice-menu-switch"
    >
      <span>
        <strong>{t("stats.label")}</strong>
        <small id={hintId}>{t("stats.hint")}</small>
      </span>
      <span className="voice-menu-switch-track" aria-hidden="true" />
    </button>
  );
}

export function LiveSending({ watchers }: { watchers: number }) {
  const t = useT(voice);
  const stats = usePictureStats("screen");
  const sent = stats?.bitrateBps ? frameParts(t, stats) : [];
  const text =
    sent.length > 0
      ? t(watchers > 0 ? "live.sending" : "live.sendingToNobody", {
          picture: sent.join(" · "),
        })
      : watchers === 0
        ? t("live.nobodyReceives")
        : stats?.bitrateBps === 0
          ? t("live.sendingNothing")
          : t("live.sendingMeasuring");
  return <p className="media-hint">{text}</p>;
}
