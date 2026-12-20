// The camera for the user alone (GEL-170): the settings and the question
// before it goes on air look through the same capture, which nothing sends.

import { useCallback, useEffect, useRef, useState } from "react";

import { backgroundFailure } from "./background.ts";
import {
  cameraErrorText,
  captureCamera,
  streamProfileFallback,
} from "./localVideo.ts";
import { stopTracks } from "./sessionState.ts";
import { useMediaSettings } from "./settings.ts";
import { useVoice } from "./voiceStore.ts";

export type CameraPreview =
  | { phase: "off" | "starting" }
  /** `note`: what the user should know about a picture that does run. */
  | { phase: "live"; stream: MediaStream; note: string | null }
  | { phase: "failed"; error: string };

const OFF: CameraPreview = { phase: "off" };

/**
 * The chosen camera's picture while `wanted`, captured again when the device,
 * the quality or the background changes and released with the caller. A camera
 * that is on in the call is shown as it runs there: some refuse a second
 * capture.
 */
export function useCameraPreview(wanted: boolean): {
  preview: CameraPreview;
  retry: () => void;
  /** Hands the running capture to the caller, who releases it from now on. */
  take: () => MediaStream | null;
} {
  const device = useMediaSettings((s) => s.videoInputId);
  const profile = useMediaSettings((s) => s.cameraProfile);
  const background = useMediaSettings((s) => s.cameraBackground);
  const onAir = useVoice((s) => s.localCamera);
  const [preview, setPreview] = useState<CameraPreview>(OFF);
  const [attempt, setAttempt] = useState(0);
  const owned = useRef<MediaStream | null>(null);
  const captures = wanted && onAir === null;

  useEffect(() => {
    if (!captures) return;
    let current = true;
    const show = (next: CameraPreview) => {
      if (current) setPreview(next);
    };
    const open = async () => {
      show({ phase: "starting" });
      try {
        let note: string | null = null;
        const stream = await captureCamera(() => {
          note = streamProfileFallback();
        });
        if (!current) {
          stopTracks(stream);
          return;
        }
        owned.current = stream;
        // Unplugged, or taken away by the system.
        stream.getVideoTracks()[0]?.addEventListener("ended", () => {
          if (owned.current === stream)
            show({
              phase: "failed",
              error: cameraErrorText(backgroundFailure(stream)),
            });
        });
        show({ phase: "live", stream, note });
      } catch (error) {
        show({ phase: "failed", error: cameraErrorText(error) });
      }
    };
    void open();
    return () => {
      current = false;
      stopTracks(owned.current);
      owned.current = null;
      setPreview(OFF);
    };
  }, [captures, device, profile, background, attempt]);

  const retry = useCallback(() => setAttempt((count) => count + 1), []);
  const take = useCallback(() => {
    const stream = owned.current;
    owned.current = null;
    return stream;
  }, []);
  return {
    preview:
      wanted && onAir ? { phase: "live", stream: onAir, note: null } : preview,
    retry,
    take,
  };
}
