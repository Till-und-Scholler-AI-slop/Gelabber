// Whether the member list is shown next to a conversation on wide screens.
// Narrow screens use the drawer button instead. Remembered per browser.
//
// A voice channel with pictures running needs the room for them: there the
// list starts closed, until the user opens or closes it there once. That
// choice is remembered on its own, so the list next to chats stays as it
// was.
//
// A voice channel's chat beside its stage (GEL-211) folds the list away
// while it is open and only the list's room lets it stand beside the
// stage. The list's button then shows it again over the chat, which takes
// the stage's place or steps aside; neither is remembered.
//
// A direct message's profile column (GEL-324) takes the list's place on
// wide screens. One flag for all direct messages, kept apart from the
// list's, closed until the user opens it.

import { create } from "zustand";

const KEY = "gelabber.members.hidden";
const VIDEO_KEY = "gelabber.members.hiddenWithVideo";
const DM_PROFILE_KEY = "gelabber.dms.profileOpen";

type PanelState = {
  /** Next to conversations and rooms without pictures. */
  hidden: boolean;
  /** Next to pictures: the user's own choice, or null for closed. */
  withVideo: boolean | null;
  /** The page shows a voice channel whose pictures run. */
  video: boolean;
  /** The open chat of the voice channel on the page needs the list's room
   * to stand beside its stage. */
  chatRoom: boolean;
  /** The user showed the list anyway, while `chatRoom`. */
  keptOverChat: boolean;
  /** The profile column next to a direct message. */
  dmProfileOpen: boolean;
};

function load(key: string): boolean | null {
  try {
    const value = localStorage.getItem(key);
    return value === null ? null : value === "1";
  } catch {
    return null;
  }
}

function save(key: string, value: boolean): void {
  try {
    localStorage.setItem(key, value ? "1" : "0");
  } catch {
    /* Storage can be blocked; the toggle still works for this tab. */
  }
}

const usePanel = create<PanelState>(() => ({
  hidden: load(KEY) ?? false,
  withVideo: load(VIDEO_KEY),
  video: false,
  chatRoom: false,
  keptOverChat: false,
  dmProfileOpen: load(DM_PROFILE_KEY) ?? false,
}));

/** The user's choice where the list is now: next to pictures or not. */
const chosenHidden = (state: PanelState): boolean =>
  state.video ? (state.withVideo ?? true) : state.hidden;

const hiddenOf = (state: PanelState): boolean =>
  chosenHidden(state) || (state.chatRoom && !state.keptOverChat);

export function useMemberPanelHidden(): boolean {
  return usePanel(hiddenOf);
}

export function toggleMemberPanel(): void {
  const state = usePanel.getState();
  if (state.chatRoom) {
    // Over the chat that folded it, or back to the chat: not remembered.
    // Shown from the user's own choice, it stays shown over the chat too.
    if (!hiddenOf(state)) {
      if (state.keptOverChat) {
        usePanel.setState({ keptOverChat: false });
        return;
      }
    } else {
      usePanel.setState({ keptOverChat: true });
      if (!chosenHidden(state)) return;
    }
  }
  setMemberPanelHidden(!chosenHidden(usePanel.getState()));
}

/** Shows or hides the list where it is now: next to pictures or not. */
export function setMemberPanelHidden(hidden: boolean): void {
  const state = usePanel.getState();
  if (chosenHidden(state) === hidden) return;
  if (state.video) {
    usePanel.setState({ withVideo: hidden });
    save(VIDEO_KEY, hidden);
  } else {
    usePanel.setState({ hidden });
    save(KEY, hidden);
  }
}

/** The voice channel's page says whether its pictures run. */
export function setMemberPanelVideo(video: boolean): void {
  if (usePanel.getState().video !== video) usePanel.setState({ video });
}

/** The voice chat says whether its open column needs the list's room
 * (GEL-211). A change starts over without the user's "show it anyway". */
export function setMemberPanelChatRoom(chatRoom: boolean): void {
  const state = usePanel.getState();
  if (state.chatRoom !== chatRoom)
    usePanel.setState({ chatRoom, keptOverChat: false });
}

/** The user opened or closed the chat: the list goes back to its fold. */
export function resetMemberPanelOverChat(): void {
  if (usePanel.getState().keptOverChat)
    usePanel.setState({ keptOverChat: false });
}

/** The user showed the list over the chat that folded it. */
export function useMemberPanelKeptOverChat(): boolean {
  return usePanel((state) => state.keptOverChat);
}

/** Whether the list is shown from the user's own choice, before any chat
 * folds it. */
export function useMemberPanelChosen(): boolean {
  return usePanel((state) => !chosenHidden(state));
}

/** The list's state outside React. */
export function memberPanelHidden(): boolean {
  return hiddenOf(usePanel.getState());
}

export function useDmProfileOpen(): boolean {
  return usePanel((state) => state.dmProfileOpen);
}

export function toggleDmProfile(): void {
  const dmProfileOpen = !usePanel.getState().dmProfileOpen;
  usePanel.setState({ dmProfileOpen });
  save(DM_PROFILE_KEY, dmProfileOpen);
}
