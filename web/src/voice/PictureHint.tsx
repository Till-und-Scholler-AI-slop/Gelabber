// The one hint on a Live's picture about why it stutters (GEL-226), with the
// step that helps. liveCauses.ts decides which.

import { useRef, useState } from "react";

import { CloseIcon, WarningIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { closeLiveHint, useLiveHint, type LiveHint } from "./liveCauses.ts";
import { LiveQuality } from "./LiveQuality.tsx";
import { setLiveViewMode, useVoice } from "./session.ts";
import { useMediaSettings } from "./settings.ts";

const TEXT = {
  encoder: "slow.encoder",
  cpu: "slow.cpu",
  upload: "slow.upload",
  download: "slow.download",
  ownerCpu: "slow.ownerCpu",
  ownerUpload: "slow.ownerUpload",
} as const satisfies Record<Exclude<LiveHint, "sound">, string>;

export function PictureHint({
  live,
  ownerName,
}: {
  /** `OWN_LIVE`, or the owner of the watched Live. */
  live: string;
  ownerName: string;
}) {
  const t = useT(voice);
  const found = useLiveHint(live);
  // The call bar shows that one.
  const hint = found === "sound" ? null : found;
  return (
    <div className="voice-video-hint" data-shown={hint !== null || undefined}>
      <div>
        <div>
          {/* Always there, so that a screen reader hears a hint as it comes. */}
          <p role="status">
            {hint ? (
              <>
                <WarningIcon size={15} />
                <span>{t(TEXT[hint], { name: ownerName })}</span>
              </>
            ) : null}
          </p>
          {hint ? <HintActions live={live} hint={hint} /> : null}
        </div>
        {hint ? (
          <IconButton
            label={t("dock.dismissNotice")}
            size="xs"
            icon={<CloseIcon size={14} />}
            onClick={() => closeLiveHint(live, hint)}
          />
        ) : null}
      </div>
    </div>
  );
}

function HintActions({ live, hint }: { live: string; hint: LiveHint }) {
  const t = useT(voice);
  const ts = useT(voiceSettings);
  const patch = useMediaSettings((s) => s.patch);
  const sharp = useMediaSettings((s) => s.screenMode === "sharp");
  const smoothView = useVoice((s) => s.liveViewModes[live] === "smooth");
  switch (hint) {
    case "encoder":
      return (
        <Button
          size="sm"
          onClick={() => {
            patch({ videoEncoder: "software" });
            closeLiveHint(live, hint);
          }}
        >
          {ts("trouble.software")}
        </Button>
      );
    case "cpu":
    case "upload":
      return (
        <>
          <LowerQuality />
          {sharp ? (
            <Button size="sm" onClick={() => patch({ screenMode: "smooth" })}>
              {t("slow.smooth")}
            </Button>
          ) : null}
        </>
      );
    case "download":
      return smoothView ? null : (
        <Button size="sm" onClick={() => setLiveViewMode(live, "smooth")}>
          {t("slow.smoothView")}
        </Button>
      );
    default:
      return null;
  }
}

function LowerQuality() {
  const t = useT(voice);
  const ts = useT(voiceSettings);
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        ref={anchor}
        size="sm"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((was) => !was)}
      >
        {t("slow.lowerQuality")}
      </Button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label={ts("quality.label")}
        placement="top-start"
        className="voice-live-quality"
      >
        <LiveQuality />
      </Popover>
    </>
  );
}
