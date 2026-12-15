// Runs before the landing page is painted and sets what its first picture
// depends on: that scripts run, which shows the controls that need them;
// which desktop app this system takes, if any, so the right offer comes
// first (opening.css); and the theme the visitor chose last. Without a
// choice the page follows the system (themes.ts).

import { desktopPlatform } from "../../../pwa/desktopRelease.ts";

const { dataset } = document.documentElement;
dataset.scripted = "";
dataset.app = desktopPlatform(navigator) ?? "none";
try {
  const theme = localStorage.getItem("gelabber.landing.theme");
  if (theme) dataset.theme = theme;
} catch {
  // A browser that keeps nothing: the system's light or dark it is.
}
