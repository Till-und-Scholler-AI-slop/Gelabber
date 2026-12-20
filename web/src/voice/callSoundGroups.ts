// The groups of call sounds under Settings > Audio: each has a switch of its
// own beneath the main one. The desktop app keeps the same table
// (desktop/call/src/sounds.rs).

import type { CueName } from "./callSoundSynth.ts";

/** A call cue: every call event has its own (callSoundSynth.ts). */
export type CallSound = Exclude<CueName, "message">;

export type CallSoundGroup =
  "presence" | "controls" | "otherMute" | "live" | "viewers" | "ptt";

/** The group of each cue, both in the order the settings list them. */
export const CALL_SOUND_GROUP: Readonly<Record<CallSound, CallSoundGroup>> = {
  joinSelf: "presence",
  joinOther: "presence",
  leaveSelf: "presence",
  leaveOther: "presence",
  muteSelf: "controls",
  unmuteSelf: "controls",
  deafen: "controls",
  undeafen: "controls",
  cameraOn: "controls",
  cameraOff: "controls",
  muteOther: "otherMute",
  unmuteOther: "otherMute",
  liveStart: "live",
  liveEnd: "live",
  viewerJoin: "viewers",
  viewerLeave: "viewers",
  pttOn: "ptt",
  pttOff: "ptt",
};

/** Which groups are heard. */
export type CallSoundGroups = Readonly<Record<CallSoundGroup, boolean>>;

export const ALL_CALL_SOUND_GROUPS: CallSoundGroups = {
  presence: true,
  controls: true,
  otherMute: true,
  live: true,
  viewers: true,
  ptt: true,
};

export const CALL_SOUND_GROUPS = Object.keys(
  ALL_CALL_SOUND_GROUPS,
) as CallSoundGroup[];

export function soundsOf(group: CallSoundGroup): CallSound[] {
  return (Object.keys(CALL_SOUND_GROUP) as CallSound[]).filter(
    (sound) => CALL_SOUND_GROUP[sound] === group,
  );
}

/** The stored choice; a group it does not hold is on. Up to v0.24 the only
 * one was `otherMuteSounds`, which names its group until the first save. */
export function storedCallSoundGroups(stored: {
  callSoundGroups?: unknown;
  otherMuteSounds?: unknown;
}): CallSoundGroups {
  const groups = { ...ALL_CALL_SOUND_GROUPS };
  if (stored.otherMuteSounds === false) groups.otherMute = false;
  const kept = stored.callSoundGroups;
  if (kept && typeof kept === "object")
    for (const group of CALL_SOUND_GROUPS) {
      const on = (kept as Record<string, unknown>)[group];
      if (typeof on === "boolean") groups[group] = on;
    }
  return groups;
}
