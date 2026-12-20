// "Live-Ton absenken, wenn jemand spricht" (GEL-215): the Lives go down
// quickly when someone starts to speak and come back slowly, so that the
// pauses between sentences do not pump. Voices and call sounds keep their
// level. The desktop app's `Ducking` (desktop/call/src/logic.rs) does the
// same by the same numbers.

import { useLiveVolumes } from "./liveVolume.ts";
import { useVoiceRoster } from "./roster.ts";
import { voiceMicrophones } from "./session.ts";
import { useMediaSettings, type DuckingStrength } from "./settings.ts";
import { useSpeakingStore } from "./speaking.ts";
import {
  effectiveVoiceVolume,
  userVolumeOf,
  useUserVolumes,
} from "./userVolume.ts";
import { useVoice } from "./voiceStore.ts";

export const DUCKING_DB: Record<DuckingStrength, number> = {
  light: -6,
  medium: -12,
  strong: -18,
};
/** A fade is 95 % of the way after this long, down and up. */
const ATTACK_MS = 50;
const RELEASE_MS = 600;
/** Closer than this to its end, a fade is over. */
const ARRIVED_DB = 0.1;
const STEP_MS = 10;

/** Where a fade at `db` towards `target` is after `elapsed` ms. */
export function duckStep(db: number, target: number, elapsed: number): number {
  const timeConstant = (target < db ? ATTACK_MS : RELEASE_MS) / 3;
  const next = target + (db - target) * Math.exp(-elapsed / timeConstant);
  return Math.abs(next - target) < ARRIVED_DB ? target : next;
}

/** How far the Lives go down now, in dB: not at all unless someone speaks
 * whom this user hears. */
function wanted(): number {
  const { liveDucking, liveDuckingStrength, liveDuckingOwn, outputVolume } =
    useMediaSettings.getState();
  const { call, users } = useSpeakingStore.getState();
  const voice = useVoice.getState();
  const deafened = voice.deafened || voice.modDeafened;
  if (!liveDucking || call === null || deafened) return 0;
  const { self } = voiceMicrophones();
  const roster = useVoiceRoster.getState().byServer[voice.serverId ?? ""] ?? {};
  const heard = Object.keys(users).some((id) => {
    // The own microphone counts only while it is open (speaking.ts).
    if (id === self) return liveDuckingOwn;
    const flags = roster[id];
    if (flags?.muted || flags?.deafened || flags?.modMuted) return false;
    const user = userVolumeOf(id);
    return effectiveVoiceVolume({ output: outputVolume, user, deafened }) > 0;
  });
  return heard ? DUCKING_DB[liveDuckingStrength] : 0;
}

/** Fades the Lives as people speak; returns the stop for tests and HMR. */
export function watchLiveDucking(): () => void {
  let db = 0;
  let target = 0;
  let steppedAt = 0;
  let timer: ReturnType<typeof setInterval> | null = null;

  const stop = () => {
    if (timer !== null) clearInterval(timer);
    timer = null;
  };
  const step = () => {
    const now = performance.now();
    db = duckStep(db, target, now - steppedAt);
    steppedAt = now;
    useLiveVolumes.setState({ ducking: 10 ** (db / 20) });
    if (db === target) stop();
  };
  const follow = () => {
    target = wanted();
    if (db === target || timer !== null) return;
    steppedAt = performance.now();
    timer = setInterval(step, STEP_MS);
  };
  const unsubscribe = [
    useSpeakingStore.subscribe(follow),
    useMediaSettings.subscribe(follow),
    useUserVolumes.subscribe(follow),
    useVoiceRoster.subscribe(follow),
    useVoice.subscribe(follow),
  ];
  return () => {
    for (const end of unsubscribe) end();
    stop();
    useLiveVolumes.setState({ ducking: 1 });
  };
}
