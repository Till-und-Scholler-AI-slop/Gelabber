import { useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { Select } from "./settingsLayout.tsx";
import {
  STREAM_PROFILES,
  VIDEO_FRAME_RATES,
  VIDEO_RESOLUTIONS,
  explicitStreamProfile,
  type StreamApply,
  type StreamKind,
  type StreamProfileId,
  type VideoFrameRate,
  type VideoResolution,
} from "./settings.ts";
import "./quality.css";

export function StreamProfileFields({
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
      <ApplyNote kind={kind} apply={apply} />
    </>
  );
}

/** What a running stream does not take over at once. */
function ApplyNote({ kind, apply }: { kind: StreamKind; apply: StreamApply }) {
  const t = useT(voiceSettings);
  if (apply !== "next") return null;
  return (
    <p className="media-hint">
      {t(
        kind === "camera" ? "quality.appliesNextCamera" : "quality.appliesNext",
      )}
    </p>
  );
}
