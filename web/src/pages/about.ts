// What the settings area "About" says about this copy of the web app.

import { OS_NAMES } from "../auth/devices.ts";
import { osFromUserAgent } from "../feedback/context.ts";

export const REPOSITORY_URL =
  "https://github.com/Till-und-Scholler-AI-slop/Gelabber";

export function releaseNotesUrl(version: string): string {
  return `${REPOSITORY_URL}/releases/tag/v${version}`;
}

/** `Web · Windows`, or just `web` (the catalog's word) when the system is
 * unknown. */
export function webPlatform(agent: string, web: string): string {
  const os = osFromUserAgent(agent);
  return os === "other" ? web : `${web} · ${OS_NAMES[os]}`;
}

/** One line that pastes into a bug report. */
export function aboutCopyText(version: string, platform: string): string {
  return `Gelabber ${version} (${platform})`;
}

/** This instance's origin, without a trailing slash. */
export function instanceAddress(): string {
  return typeof window === "undefined" ? "" : window.location.origin;
}

/** The licence texts the web image serves. */
export const WEB_LICENCES: readonly { name: string; href: string }[] = [
  { name: "Inter", href: "/inter-license.txt" },
  { name: "Gemunu Libre", href: "/gemunu-libre-license.txt" },
  { name: "JetBrains Mono", href: "/jetbrains-mono-license.txt" },
  { name: "Unicode (Emoji)", href: "/emoji-license.txt" },
  { name: "RNNoise", href: "/audio/RNNOISE-LICENSE.txt" },
  { name: "DeepFilterNet", href: "/audio/DEEPFILTERNET-LICENSE.txt" },
];
