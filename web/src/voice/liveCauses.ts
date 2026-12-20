// Why a Live stutters, for the hint on its picture (PictureHint.tsx,
// GEL-226). Each report of the media connection is read for signs of a
// cause; a sign has to hold for ten seconds before the hint shows, and to
// be gone as long before it goes. The own Live's state also goes to the
// call (`sig` kind `q`), so that its viewers learn whose side it is on.

import { create } from "zustand";

import { serverAtLeast } from "../serverVersion.ts";
import type { LiveLimit } from "../ws/protocol.ts";
import {
  CALL_QUALITY_LIMITS,
  useVoiceDiagnostics,
  type PictureStats,
  type PictureStrain,
} from "./diagnostics.ts";
import { liveCarriesCall } from "./localSourceAudio.ts";
import { voice } from "./sessionState.ts";
import {
  useMediaSettings,
  videoSendBudget,
  type MediaSettings,
} from "./settings.ts";
import { useVoice, type VoiceState } from "./voiceStore.ts";

/** How long a sign has to hold, or be gone, until it counts. */
export const CAUSE_HOLD_MS = 10_000;
/** Freezes and losses come in bursts: one counts this long. */
export const BURST_MS = 4_000;
/** How often the call hears of a change at most. */
export const LIMIT_SEND_MS = 5_000;
/** A sent picture with less than these shares of the captured pixels, of
 * the chosen frame rate, is smaller, slower than chosen. An encoder rounds
 * sizes, and a film has 24 of 30 frames. */
const SMALLER = 0.8;
const SLOWER = 0.75;

/** What is measured here. */
export type LiveCause = "encoder" | "cpu" | "upload" | "download";
/** What a picture's hint can be about, most important first. `sound` is the
 * call bar's warning that the Live carries the call (GEL-230): while it
 * shows, the picture stays quiet. */
const HINTS = [
  "sound",
  "encoder",
  "cpu",
  "upload",
  "download",
  "ownerCpu",
  "ownerUpload",
] as const;
export type LiveHint = (typeof HINTS)[number];

/** A sign since when it is there (or gone), and whether that counts yet. */
type Sign = { there: boolean; since: number; counts: boolean };

export type LiveWatch = {
  signs: Partial<Record<LiveCause, Sign>>;
  /** Closed by the user, or said once: not again in this Live. */
  closed: ReadonlySet<LiveHint>;
  /** The codec this Live was last encoded in by hardware. */
  hardwareCodec: string | null;
  frozeAt: number | null;
  lostAt: number | null;
};

export const NEW_LIVE: LiveWatch = {
  signs: {},
  closed: new Set(),
  hardwareCodec: null,
  frozeAt: null,
  lostAt: null,
};

export type PictureReport = { stats: PictureStats; strain: PictureStrain };

/** The sign a moment later. */
export function follow(
  sign: Sign | undefined,
  there: boolean,
  now: number,
): Sign {
  const before = sign ?? { there: false, since: now, counts: false };
  const since = before.there === there ? before.since : now;
  return {
    there,
    since,
    counts: now - since >= CAUSE_HOLD_MS ? there : before.counts,
  };
}

/** The own Live after one more report; without one nothing is wrong. */
export function followOwn(
  live: LiveWatch,
  report: PictureReport | null,
  settings: Pick<
    MediaSettings,
    | "videoEncoder"
    | "cameraProfile"
    | "screenProfile"
    | "videoUploadLimit"
    | "economyMode"
  >,
  now: number,
): LiveWatch {
  const { signs } = live;
  const failed =
    settings.videoEncoder === "auto" &&
    report?.strain.hardware === false &&
    live.hardwareCodec !== null &&
    report.stats.codec === live.hardwareCodec;
  const encoder = follow(signs.encoder, failed, now);
  return {
    ...live,
    signs: {
      encoder,
      cpu: follow(signs.cpu, report?.strain.limitation === "cpu", now),
      upload: follow(
        signs.upload,
        report?.strain.limitation === "bandwidth" &&
          // The user's own limit is no news to them.
          videoSendBudget(settings) === null &&
          reduced(report),
        now,
      ),
    },
    closed:
      signs.encoder?.counts && !encoder.counts
        ? new Set(live.closed).add("encoder")
        : live.closed,
    hardwareCodec: report?.strain.hardware
      ? report.stats.codec
      : live.hardwareCodec,
  };
}

/** Whether the picture sent is really smaller or slower than chosen. */
function reduced({ stats, strain }: PictureReport): boolean {
  const pixels = stats.width && stats.height ? stats.width * stats.height : 0;
  return (
    (strain.sourcePixels !== null && pixels < strain.sourcePixels * SMALLER) ||
    (strain.maxFps !== null &&
      stats.fps !== null &&
      stats.fps < strain.maxFps * SLOWER)
  );
}

/** Someone else's Live after one more report: the own connection is the
 * cause only when the picture froze and its packets were lost here. */
export function followWatched(
  live: LiveWatch,
  report: PictureReport | null,
  now: number,
): LiveWatch {
  const strain = report?.strain;
  const frozeAt = strain?.froze ? now : live.frozeAt;
  const lostAt =
    (strain?.loss ?? 0) >= CALL_QUALITY_LIMITS.loss[0] ? now : live.lostAt;
  const recent = (at: number | null) => at !== null && now - at < BURST_MS;
  return {
    ...live,
    signs: {
      download: follow(
        live.signs.download,
        report !== null && recent(frozeAt) && recent(lostAt),
        now,
      ),
    },
    frozeAt,
    lostAt,
  };
}

/** What limits the own Live, as the call hears it. */
export function limitOf(live: LiveWatch | undefined): LiveLimit | null {
  if (live?.signs.cpu?.counts) return "cpu";
  return live?.signs.upload?.counts ? "bw" : null;
}

/** The one hint a picture shows. */
export function hintOf(
  live: LiveWatch = NEW_LIVE,
  {
    ownerLimit,
    soundWarning = false,
  }: { ownerLimit?: LiveLimit; soundWarning?: boolean } = {},
): LiveHint | null {
  const applies: Record<LiveHint, boolean | undefined> = {
    sound: soundWarning,
    encoder: live.signs.encoder?.counts,
    cpu: live.signs.cpu?.counts,
    upload: live.signs.upload?.counts,
    download: live.signs.download?.counts,
    ownerCpu: ownerLimit === "cpu",
    ownerUpload: ownerLimit === "bw",
  };
  return HINTS.find((hint) => applies[hint] && !live.closed.has(hint)) ?? null;
}

/** The own Live among `lives`; the others are there by their owner. */
export const OWN_LIVE = "own";

export const useLiveCauses = create<{
  lives: Readonly<Record<string, LiveWatch>>;
}>(() => ({ lives: {} }));

/** The hint for the own Live (`OWN_LIVE`) or that of `owner`. */
export function useLiveHint(owner: string | null): LiveHint | null {
  const ownerLimit = useVoice((s) => (owner ? s.liveLimits[owner] : undefined));
  const soundWarning = useVoice((s) => owner === OWN_LIVE && liveCarriesCall(s));
  return useLiveCauses((s) =>
    owner ? hintOf(s.lives[owner], { ownerLimit, soundWarning }) : null,
  );
}

/** Not again until this Live ends. */
export function closeLiveHint(owner: string, hint: LiveHint): void {
  useLiveCauses.setState(({ lives }) => {
    const live = lives[owner] ?? NEW_LIVE;
    const closed = new Set(live.closed).add(hint);
    return { lives: { ...lives, [owner]: { ...live, closed } } };
  });
}

/** The Live ended; without an owner, the call. */
export function forgetLiveCauses(owner?: string): void {
  useLiveCauses.setState(({ lives }) => {
    if (owner === undefined) return { lives: {} };
    const running = { ...lives };
    delete running[owner];
    return { lives: running };
  });
}

/** Reads the latest report for every Live sent or watched, and tells the
 * call what limits the own one. */
export function followLiveCauses(now = performance.now()): void {
  const state = useVoice.getState();
  if (state.status !== "joined") return;
  const { pictures, strains } = useVoiceDiagnostics.getState();
  const reportOf = (key: string | undefined): PictureReport | null => {
    const stats = key === undefined ? undefined : pictures[key];
    const strain = key === undefined ? undefined : strains[key];
    return stats && strain ? { stats, strain } : null;
  };
  // A Live nobody here watches now keeps only what was closed.
  const lives = Object.fromEntries(
    Object.entries(useLiveCauses.getState().lives).map(([owner, live]) => [
      owner,
      watched(state, owner) ? live : { ...NEW_LIVE, closed: live.closed },
    ]),
  );
  if (watched(state, OWN_LIVE))
    lives[OWN_LIVE] = followOwn(
      lives[OWN_LIVE] ?? NEW_LIVE,
      reportOf("screen"),
      useMediaSettings.getState(),
      now,
    );
  for (const owner of Object.keys(state.sourceSubscriptions))
    if (watched(state, owner))
      lives[owner] = followWatched(
        lives[owner] ?? NEW_LIVE,
        reportOf(state.remote[owner]?.s?.getVideoTracks()[0]?.id),
        now,
      );
  useLiveCauses.setState({ lives });
  sendLiveLimit(state, limitOf(lives[OWN_LIVE]), now);
}

function watched(state: VoiceState, owner: string): boolean {
  return owner === OWN_LIVE
    ? state.localScreen !== null
    : state.sourceSubscriptions[owner]?.s === true;
}

function sendLiveLimit(
  state: VoiceState,
  limit: LiveLimit | null,
  now: number,
): void {
  const { sentLimit } = voice;
  if (
    limit === sentLimit.limit ||
    now - sentLimit.at < LIMIT_SEND_MS ||
    !state.serverId ||
    !state.channelId ||
    // Only the seat that announced its Live has a limit to tell.
    voice.awaitingJoin ||
    !voice.announced.has("s") ||
    // A v0.25 server refuses the kind (remove in v0.27).
    !serverAtLeast(0, 26)
  )
    return;
  voice.sentLimit = { limit, at: now };
  voice.deps?.gateway.send({
    op: "sig",
    t: "q",
    s: state.serverId,
    c: state.channelId,
    r: limit,
  });
}
