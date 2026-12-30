// "Fehlerbehebung" at the end of Settings › Audio and Settings › Video
// (GEL-190): how video is encoded, and the way back to the defaults.

import { confirmAction } from "../components/confirm.ts";
import { notify } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { Select } from "../components/ui/Select.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { useVoiceDiagnostics } from "./diagnostics.ts";
import { resetAudioVideoSettings, useMediaSettings } from "./settings.ts";
import { SettingRow, SwitchLine } from "./settingsLayout.tsx";
import {
  asPreferredCodec,
  CODEC_NAMES,
  sendableCodecs,
  type PreferredCodec,
} from "./videoCodec.ts";

export function Troubleshooting({ video }: { video: boolean }) {
  const t = useT(voiceSettings);
  return (
    <details className="media-disclosure">
      <summary>{t("trouble.title")}</summary>
      <div className="media-disclosure-body">
        {video ? <VideoEncoding /> : null}
        <SettingRow label={t("trouble.settings")}>
          <div>
            <Button size="sm" onClick={() => void askReset()}>
              {t("trouble.reset")}
            </Button>
          </div>
          <p className="media-hint">{t("trouble.resetHint")}</p>
        </SettingRow>
      </div>
    </details>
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
  const pictureStats = useMediaSettings((s) => s.pictureStats);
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
      <SettingRow label={t("trouble.software")} htmlFor="video-software">
        <SwitchLine
          id="video-software"
          checked={software}
          onChange={(on) => patch({ videoEncoder: on ? "software" : "auto" })}
        >
          {t("trouble.softwareHint")}
        </SwitchLine>
      </SettingRow>
      <SettingRow label={t("trouble.codec")} htmlFor="video-codec">
        <Select
          id="video-codec"
          value={chosen}
          aria-describedby="video-codec-hint"
          onChange={(event) =>
            patch({ preferredCodec: asPreferredCodec(event.target.value) })
          }
        >
          <option value="auto">{t("trouble.codecAuto")}</option>
          {sendable.map((codec) =>
            codec === "auto" ? null : (
              <option key={codec} value={codec}>
                {CODEC_NAMES[codec]}
              </option>
            ),
          )}
        </Select>
        <p id="video-codec-hint" className="media-hint">
          {t("trouble.codecHint")}
        </p>
        {refused ? (
          <p className="media-hint" role="status">
            {t("trouble.codecNotAllowed", { codec: CODEC_NAMES[chosen] })}
          </p>
        ) : null}
      </SettingRow>
      <SettingRow label={t("trouble.pictureStats")} htmlFor="picture-stats">
        <SwitchLine
          id="picture-stats"
          checked={pictureStats}
          onChange={(on) => patch({ pictureStats: on })}
        />
      </SettingRow>
    </>
  );
}
