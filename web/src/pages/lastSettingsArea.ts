// The settings area each account opened last, kept on this device: where the
// gear and Strg+, lead outside a call (GEL-210).

import { create } from "zustand";
import { persist } from "zustand/middleware";

import { useUserId } from "../auth/scope.ts";
import { useFeedbackStatus } from "../feedback/queries.ts";
import { useVoice } from "../voice/voiceStore.ts";
import { entrySettingsArea, type SettingsArea } from "./settingsAreas.ts";

export const useLastSettingsArea = create<{ byUser: Record<string, string> }>()(
  persist(() => ({ byUser: {} }), {
    name: "gelabber.last-settings-area",
    version: 1,
  }),
);

export function rememberSettingsArea(userId: string, area: SettingsArea): void {
  const { byUser } = useLastSettingsArea.getState();
  if (byUser[userId] !== area)
    useLastSettingsArea.setState({ byUser: { ...byUser, [userId]: area } });
}

/** The area the gear and Strg+, open now. */
export function useSettingsEntry(): SettingsArea {
  const userId = useUserId();
  const last = useLastSettingsArea((state) =>
    userId ? state.byUser[userId] : undefined,
  );
  const inCall = useVoice((state) => state.status === "joined");
  const feedback = useFeedbackStatus().data?.enabled === true;
  return entrySettingsArea(inCall, last, feedback);
}
