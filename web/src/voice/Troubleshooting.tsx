// "Fehlerbehebung" at the end of Settings › Ton & Video (GEL-190): how video
// is encoded, the browser's own noise filter, and the way back to the
// defaults.

import { confirmAction } from "../components/confirm.ts";
import {
  SelectRow,
  SettingRow,
  SettingsFold,
  SwitchRow,
} from "../components/SettingsRows.tsx";
import { notify } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { useVoiceDiagnostics } from "./diagnostics.ts";
import { resetAudioVideoSettings, useMediaSettings } from "./settings.ts";
import {
  asPreferredCodec,
  CODEC_NAMES,
  sendableCodecs,
  type PreferredCodec,
} from "./videoCodec.ts";

export function Troubleshooting() {
  const t = useT(voiceSettings);
  const tv = useT(voice);
  const browserFilter = useMediaSettings((s) => s.processingMode === "browser");
  const noise = useMediaSettings((s) => s.noiseSuppression);
  const stats = useMediaSettings((s) => s.pictureStats);
  const patch = useMediaSettings((s) => s.patch);
  return (
    <SettingsFold setting="troubleshooting" title={t("trouble.title")}>
      <SwitchRow
        id="stream-stats"
        setting="picture-stats"
        label={tv("stats.label")}
        hint={tv("stats.hint")}
        checked={stats}
        onChange={(pictureStats) => patch({ pictureStats })}
      />
      <VideoEncoding />
      <SwitchRow
        id="browser-filter"
        setting="browser-filter"
        label={t("mode.browser")}
        hint={t("mode.browserHint")}
        checked={browserFilter}
        onChange={(on) =>
          patch({ processingMode: on ? "browser" : "enhanced" })
        }
      />
      {browserFilter ? (
        <SwitchRow
          id="ns"
          label={t("advanced.noise")}
          checked={noise}
          onChange={(noiseSuppression) => patch({ noiseSuppression })}
        />
      ) : null}
      <SettingRow
        setting="reset"
        label={t("trouble.reset")}
        hint={t("trouble.resetHint")}
      >
        <Button size="sm" onClick={() => void askReset()}>
          {t("trouble.resetConfirm")}
        </Button>
      </SettingRow>
    </SettingsFold>
  );
}

async function askReset(): Promise<void> {
  const confirmed = await confirmAction({
    title: translate(voiceSettings, "trouble.resetTitle"),
    message: translate(voiceSettings, "trouble.resetHint"),
    confirmLabel: translate(voiceSettings, "trouble.resetConfirm"),
  });
  if (!confirmed) return;
  resetAudioVideoSettings();
  notify(translate(voiceSettings, "trouble.resetDone"));
}

function VideoEncoding() {
  const t = useT(voiceSettings);
  const software = useMediaSettings((s) => s.videoEncoder === "software");
  const patch = useMediaSettings((s) => s.patch);
  const sendable = sendableCodecs();
  const stored = useMediaSettings((s) => s.preferredCodec);
  const chosen: PreferredCodec = sendable.includes(stored) ? stored : "auto";
  const roomCodecs = useVoiceDiagnostics((s) =>
    s.polling.voice ? (s.latest?.caps.video?.roomCodecs ?? null) : null,
  );
  const refused =
    chosen !== "auto" &&
    roomCodecs !== null &&
    !roomCodecs.includes(`video/${chosen}`);
  return (
    <>
      <SwitchRow
        id="video-software"
        setting="software-video"
        label={t("trouble.software")}
        hint={t("trouble.softwareHint")}
        checked={software}
        onChange={(on) => patch({ videoEncoder: on ? "software" : "auto" })}
      />
      <SelectRow<PreferredCodec>
        id="video-codec"
        setting="codec"
        label={t("trouble.codec")}
        hint={
          refused ? (
            <span role="status">
              {t("trouble.codecNotAllowed", { codec: CODEC_NAMES[chosen] })}
            </span>
          ) : (
            t("trouble.codecHint")
          )
        }
        options={[
          { value: "auto", label: t("trouble.codecAuto") },
          ...sendable.flatMap((codec) =>
            codec === "auto"
              ? []
              : [{ value: codec, label: CODEC_NAMES[codec] }],
          ),
        ]}
        value={chosen}
        onChange={(codec) => patch({ preferredCodec: asPreferredCodec(codec) })}
      />
    </>
  );
}
