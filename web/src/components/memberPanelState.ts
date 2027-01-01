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
// The look-up beside the chat (LookUp.tsx) takes the list's or the profile's
// place while it is open: one thing at a time stands at the right.
//
// A direct message's profile column (GEL-324) takes the list's place on
// wide screens. One flag for all direct messages, kept apart from the
// list's, closed until the user opens it.

import { create } from "zustand";

import { readStored, writeStored } from "../lib/storage.ts";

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
  /** The open look-up, by its conversation and account. */
  lookUp: { scope: string; tab: LookUpTab } | null;
  /** It stands beside the chat, not in its place. */
  lookUpBeside: boolean;
};

export type LookUpTab = "all" | "pins" | "media" | "files" | "links";

function load(key: string): boolean | null {
  const value = readStored(key);
  return value === null ? null : value === "1";
}

function save(key: string, value: boolean): void {
  writeStored(key, value ? "1" : "0");
}

const usePanel = create<PanelState>(() => ({
  hidden: load(KEY) ?? false,
  withVideo: load(VIDEO_KEY),
  video: false,
  chatRoom: false,
  keptOverChat: false,
  dmProfileOpen: load(DM_PROFILE_KEY) ?? false,
  lookUp: null,
  lookUpBeside: false,
}));

/** The user's choice where the list is now: next to pictures or not. */
const chosenHidden = (state: PanelState): boolean =>
  state.video ? (state.withVideo ?? true) : state.hidden;

const lookUpBeside = (state: PanelState): boolean =>
  state.lookUp !== null && state.lookUpBeside;

const hiddenOf = (state: PanelState): boolean =>
  lookUpBeside(state) ||
  chosenHidden(state) ||
  (state.chatRoom && !state.keptOverChat);

export function useMemberPanelHidden(): boolean {
  return usePanel(hiddenOf);
}

export function toggleMemberPanel(): void {
  const state = usePanel.getState();
  if (lookUpBeside(state)) {
    usePanel.setState({ lookUp: null });
    if (hiddenOf(usePanel.getState())) toggleMemberPanel();
    return;
  }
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
  return usePanel((state) => state.dmProfileOpen && !lookUpBeside(state));
}

export function toggleDmProfile(): void {
  const state = usePanel.getState();
  const dmProfileOpen = lookUpBeside(state) || !state.dmProfileOpen;
  usePanel.setState({
    dmProfileOpen,
    lookUp: lookUpBeside(state) ? null : state.lookUp,
  });
  save(DM_PROFILE_KEY, dmProfileOpen);
}

/** The tab of the look-up open in this conversation, or null. */
export function useLookUp(scope: string): LookUpTab | null {
  return usePanel((state) =>
    state.lookUp?.scope === scope ? state.lookUp.tab : null,
  );
}

export function openLookUp(scope: string, tab: LookUpTab): void {
  usePanel.setState({ lookUp: { scope, tab } });
}

/** Closes the look-up of this conversation; another's stays. */
export function closeLookUp(scope: string): void {
  if (usePanel.getState().lookUp?.scope === scope)
    usePanel.setState({ lookUp: null });
}

/** Whether the look-up has room beside the chat. */
export function setLookUpBeside(beside: boolean): void {
  if (usePanel.getState().lookUpBeside !== beside)
    usePanel.setState({ lookUpBeside: beside });
}
