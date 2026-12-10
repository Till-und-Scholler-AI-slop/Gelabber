// The chosen noise filter does not run (GEL-233): what runs instead, why,
// and what helps, with "Erneut versuchen" where another try may. Under the
// filter in Settings → Audio, the call's microphone settings and the
// microphone test; the call bar's microphone carries a mark meanwhile.
import { useT, type TFunction } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { Button } from "../components/ui/Button.tsx";
import { retryNoiseFilter, type FilterMismatch } from "./audioProcessing.ts";
import { AUDIO_PROCESSING, type AudioProcessingMode } from "./settings.ts";

function filterFallbackText(
  t: TFunction<typeof voiceSettings.de>,
  chosen: AudioProcessingMode,
  mismatch: FilterMismatch,
): string {
  const running = t(`fallback.running.${mismatch.running}`, {
    chosen: t(AUDIO_PROCESSING[chosen].label),
  });
  return `${running} ${t(`fallback.reason.${mismatch.reason}`)}`;
}

export function NoiseFilterFallback({
  chosen,
  mismatch,
  id,
  className,
  onRetry = retryNoiseFilter,
}: {
  chosen: AudioProcessingMode;
  mismatch: FilterMismatch;
  id?: string;
  /** The status line's own class where it sits. */
  className?: string;
  onRetry?: () => void;
}) {
  const t = useT(voiceSettings);
  return (
    <div className="voice-filter-fallback">
      <p id={id} role="status" className={className}>
        {filterFallbackText(t, chosen, mismatch)}
      </p>
      {mismatch.retry ? (
        <Button size="sm" variant="ghost" onClick={() => onRetry()}>
          {t("fallback.retry")}
        </Button>
      ) : null}
    </div>
  );
}
