import { useId, type ReactNode } from "react";

import { useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { useVoice } from "./session.ts";
import { useMediaSettings } from "./settings.ts";
import { StreamProfileFields } from "./StreamProfileFields.tsx";
import "./room.css";

export function LiveQuality({ children }: { children?: ReactNode }) {
  const t = useT(voiceSettings);
  const id = useId();
  const live = useVoice((s) => s.sharing);
  const profile = useMediaSettings((s) => s.screenProfile);
  const apply = useMediaSettings((s) => s.screenProfileApply);
  const patch = useMediaSettings((s) => s.patch);
  return (
    <div role="group" aria-labelledby={id} className="voice-live-quality">
      <h3 id={id} className="voice-live-menu-title">
        {t("quality.label")}
      </h3>
      {children}
      <StreamProfileFields
        kind="screen"
        name="live-menu-profile"
        value={profile}
        apply={live ? apply : "idle"}
        onChange={(screenProfile) => patch({ screenProfile })}
      />
    </div>
  );
}
