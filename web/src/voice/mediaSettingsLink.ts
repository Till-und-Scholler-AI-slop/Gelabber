// Every way to the call's settings leads to Settings › Ton & Video (#570):
// the call keeps running and its bar stays in view. The diagnostics have a
// page behind it.

import { useNavigate } from "@tanstack/react-router";
import { useCallback } from "react";

export type MediaSettingsTarget = "audio" | "video" | "diagnostics";

/** The page of `target`, and the hash of the camera on it. */
export function mediaSettingsRoute(target: MediaSettingsTarget) {
  return {
    to: "/settings/$area",
    params: { area: target === "diagnostics" ? "diagnostics" : "media" },
    hash: target === "video" ? "camera" : undefined,
  } as const;
}

/** Opens Settings on `target`. */
export function useOpenMediaSettings(): (target: MediaSettingsTarget) => void {
  const navigate = useNavigate();
  return useCallback(
    (target) => void navigate(mediaSettingsRoute(target)),
    [navigate],
  );
}
