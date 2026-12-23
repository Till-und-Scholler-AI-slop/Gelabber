// "Letzte Unterhaltungen auf diesem Gerät speichern" (GEL-339), per device:
// on in the installed app and off in a browser tab until someone chooses.

import { create } from "zustand";

import { useInstallation } from "../pwa/install.ts";

const KEY = "gelabber.saveConversations";

/** `null`: nobody chose on this device. */
type Choice = "on" | "off" | null;

function load(): Choice {
  try {
    const saved = globalThis.localStorage?.getItem(KEY);
    return saved === "on" || saved === "off" ? saved : null;
  } catch {
    return null;
  }
}

export const useSavingChoice = create<{ choice: Choice }>(() => ({
  choice: load(),
}));

if (typeof window !== "undefined")
  window.addEventListener("storage", (event) => {
    if (event.key === KEY || event.key === null)
      useSavingChoice.setState({ choice: load() });
  });

const saves = (choice: Choice, installed: boolean) =>
  choice === null ? installed : choice === "on";

export function savesConversations(): boolean {
  return saves(
    useSavingChoice.getState().choice,
    useInstallation.getState().standalone,
  );
}

export function useSavesConversations(): boolean {
  const choice = useSavingChoice((state) => state.choice);
  const installed = useInstallation((state) => state.standalone);
  return saves(choice, installed);
}

export function chooseSaving(on: boolean): void {
  const choice = on ? "on" : "off";
  try {
    localStorage.setItem(KEY, choice);
  } catch {
    /* Chosen for this session only when storage is disabled. */
  }
  useSavingChoice.setState({ choice });
}
