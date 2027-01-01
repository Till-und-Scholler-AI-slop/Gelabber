// Compact WS frames (issue #6 + #8 + #10). Short keys, no extra envelope.
// Chat events stay on `op: "e"`. Presence/typing are live-only (`p` / `y`).
// Signaling is `op: "sig"` — live only.

import type { Locale, TimeFormat } from "../i18n/locale.ts";

export type EventType = "c" | "e" | "d";

export type Topic = {
  s: string;
  c?: string;
};

/** Presence plane. SDP and ICE are not gateway ops. `sm` and `sd`: a
 * moderator muted or deafened `u` for everyone (GEL-145); only the server
 * sends them. */
export type SigType =
  "j" | "l" | "p" | "u" | "m" | "d" | "r" | "w" | "sm" | "sd" | "seat" | "q";
/** What limits a Live at its owner (GEL-226): the upload or the device. */
export type LiveLimit = "bw" | "cpu";
export type TrackKind = "a" | "v" | "s" | "sa";

export type VoiceEntry = {
  u: string;
  c: string;
  m?: boolean;
  d?: boolean;
  /** Muted, deafened by a moderator (GEL-145). */
  sm?: boolean;
  sd?: boolean;
  /** Publishes a screen: Live. Not the server, unlike a frame's `s`. */
  s?: boolean;
  /** With `s`: when the Live began (ms since the epoch). Lives stand in
   * this order. */
  ls?: number;
  /** Publishes a camera (GEL-165). */
  v?: boolean;
  /** Their seat in the room view, from 0 (GEL-205). Absent: all are
   * taken. */
  seat?: number;
};

/** The call in an occupied voice channel (GEL-162): when it began, on the
 * server's clock (ms since the epoch; absent when the server lost it), and
 * the status line the people there set. */
export type CallEntry = { c: string; since?: number; status?: string };

/** The status of voice channel `c` (GEL-162); none without `text`. A client
 * sends it to set the status, the server when it changed. */
export type VoiceStatusFrame = {
  op: "vst";
  s: string;
  c: string;
  text?: string;
};

/** A new preview image of the Live of `u` in voice channel `c` (GEL-222),
 * `n` higher each time; without `n` it has none any more. */
export type LivePreviewFrame = {
  op: "lp";
  s: string;
  c: string;
  u: string;
  n?: number;
};

/** The whiteboard of server `s` (GEL-284): open on this socket (`on`), or its
 * change `n`; checked in whiteboard/elements.ts. */
export type WhiteboardFrame = {
  op: "wb";
  s: string;
  [field: string]: unknown;
};

/** Where `u` points on the whiteboard of server `s`, in board units; without
 * a place they closed it on that device. */
export type WhiteboardCursorFrame = {
  op: "wbc";
  s: string;
  u: string;
  x?: number;
  y?: number;
};

export type SigClientFrame = {
  op: "sig";
  t: Exclude<SigType, "r" | "sm" | "sd">;
  s: string;
  c: string;
  k?: TrackKind;
  on?: boolean;
  /** `t: "w"`: the owner of the Live being watched. */
  o?: string;
  /** `t: "j"`: take the call over (GEL-304): every other device of the
   * account loses its seat. Only on the join the user chose it for. */
  x?: true;
  /** `t: "j"`: "Anrufen" in a conversation (GEL-322): starts its call and
   * rings the others. Only on that join; any other one joins a call that
   * runs. */
  ring?: true;
  /** `t: "seat"`: the seat to take in the room view (GEL-205). */
  seat?: number;
  /** `t: "q"`: what limits the own Live (GEL-226); `null` is nothing. */
  r?: LiveLimit | null;
};

/** Online, away, do not disturb (#590), offline. */
export type PresenceStatus = "o" | "i" | "d" | "x";

const PRESENCE_STATUSES: readonly string[] = ["o", "i", "d", "x"];

/** A status this client does not know (a newer server's) is someone who is
 * connected all the same: online. */
export function presenceStatusOf(raw: unknown): PresenceStatus {
  return typeof raw === "string" && PRESENCE_STATUSES.includes(raw)
    ? (raw as PresenceStatus)
    : "o";
}

export type ClientFrame =
  | { op: "h" }
  /** No server knows this one: each answers `err` `bad_request`, and nothing
   * else happens. The server never answers `h`. */
  | { op: "?" }
  | { op: "s"; s: string; c?: string; n?: number; ep?: string }
  | { op: "u"; s: string; c?: string }
  /** `a`: input or speech on this device in the last seconds, for the AFK
   * channel (GEL-198). */
  | { op: "p"; st?: "o" | "i"; a?: boolean }
  /** The page is in front (#243): no Web Push for the account meanwhile.
   * `c`: the conversation it shows there, for the account's `nf` (GEL-125). */
  | { op: "f"; on: boolean; c?: string }
  | { op: "y"; s: string; c: string; on: boolean }
  /** Opens or closes a server's whiteboard; the own pointer on it. */
  | { op: "wb"; s: string; on: boolean }
  | { op: "wbc"; s: string; x: number; y: number }
  | VoiceStatusFrame
  | SigClientFrame;

export type ChatEvent = {
  op: "e";
  t: EventType;
  s: string;
  c?: string;
  n: number;
  ep?: string;
  r?: number;
  i?: string;
  d?: unknown;
};

export type SigEvent = {
  op: "sig";
  t: SigType;
  s: string;
  c?: string;
  u?: string;
  k?: TrackKind;
  on?: boolean;
  m?: boolean;
  d?: boolean;
  /** `t: "j"`: muted, deafened by a moderator (GEL-145). */
  sm?: boolean;
  sd?: boolean;
  snap?: VoiceEntry[];
  /** With `snap`: the channels' calls (GEL-162). */
  calls?: CallEntry[];
  /** Existing occupant replay, not a new arrival. */
  replay?: boolean;
  /** `t: "w"`: every owner whose Live `u` watches in `c`; `[]` is none. */
  w?: string[];
  /** `t: "j"` and `"seat"`: where `u` sits in the room view (GEL-205). */
  seat?: number;
  /** `t: "q"`: what limits the Live of `u` (GEL-226). Absent: nothing, as
   * after each `p` or `u` of the Live. */
  r?: LiveLimit;
};

export type ErrFrame = {
  op: "err";
  e: string;
  /** Why, where `e` alone does not say: "channel_full" (GEL-158). On a
   * refused `vst` "voice_status" (GEL-162), on a refused seat of the room view
   * "voice_seat" (GEL-205): being in the call is not concerned. On a
   * whiteboard that was not opened "whiteboard" (GEL-284): the server's topic
   * is not. */
  r?: string;
  s?: string;
  c?: string;
};

/** The `r` of an `err` about opening a whiteboard. */
export const WHITEBOARD_REFUSED = "whiteboard";

export type PresenceEntry = { u: string; st: PresenceStatus };

export type PresenceFrame = {
  op: "p";
  s: string;
  u?: string;
  st?: PresenceStatus;
  snap?: PresenceEntry[];
};

export type TypingFrame = {
  op: "y";
  s: string;
  c: string;
  u: string;
  on: boolean;
  /** The typist's style (`typingStyleOf`), absent for the default. */
  st?: number;
};

/** A message of a subscribed conversation was pinned or unpinned
 * (GEL-116). */
export type PinFrame = {
  op: "pin";
  s: string;
  c: string;
  m: string;
  on: boolean;
};

/** Post `p` of forum `c` is new or changed, or with `x` was deleted
 * (GEL-272). To the subscribers of the forum and of the post; it is not
 * replayed after a gap. */
export type PostFrame = {
  op: "po";
  s: string;
  c: string;
  p: string;
  x?: true;
};

/** Frames for every socket of the account, whatever it subscribed to. */
export type AccountFrame =
  | {
      /** Group conversation `c` was created, renamed, or someone joined or
       * left it (GEL-311): read it again; a 404 means the account is no
       * longer a member. */
      op: "group";
      c: string;
    }
  | {
      /** Notification settings changed on some device: fetch them again. */
      op: "ns";
    }
  | {
      /** How the account's clients show messages changed on some device
       * (GEL-244): fetch it again. */
      op: "ds";
    }
  | {
      /** Read positions moved on some device (#244). */
      op: "rd";
      d: ReadSync[];
    }
  | {
      /** The account's language changed on some device. */
      op: "lc";
      l: Locale;
    }
  | {
      /** The account's time format changed on some device (GEL-260). */
      op: "tf";
      f: TimeFormat;
    }
  | {
      /** The account's manual presence (#590) changed on some device or
       * ran out: `m` the mode, `u` its end (none: until changed). */
      op: "pm";
      m: string;
      u?: string;
    }
  | {
      /** A join request was accepted: the account is now a member of `s`. */
      op: "jn";
      s: string;
    }
  | {
      /** The account accepted the rules of server `s` on some device
       * (GEL-160). */
      op: "ra";
      s: string;
    }
  | {
      /** The account confirmed a content warning in server `s` on some
       * device (GEL-264): that of channel `c`, or without `c` the 18+
       * server's own. */
      op: "ca";
      s: string;
      c?: string;
    }
  | {
      /** The account's request to join server `s`, named `n`, was declined;
       * `u` is when it may ask again (GEL-150, discover/joinNotices.ts). */
      op: "jd";
      s: string;
      n: unknown;
      i?: unknown;
      u: unknown;
    }
  | {
      /** The pending join requests of server `s` changed; `n` are open.
       * On connecting it comes for every server whose requests the account
       * answers. `w` announces new ones (GEL-146,
       * discover/joinNotices.ts). */
      op: "jq";
      s: string;
      n: number;
      w?: unknown;
    }
  | {
      /** The open flags of server `s` changed (GEL-136); `n` are open.
       * Only its flag moderators get it. */
      op: "fl";
      s: string;
      n: number;
    }
  | {
      /** One of the account's reports was handled (GEL-136): the notice
       * `n`, checked where it is applied. */
      op: "rh";
      n: unknown;
    }
  | {
      /** Friends or friend requests changed (#563): fetch them again.
       * With `n` someone sent the account a friend request or accepted
       * its own (GEL-242); `n` is checked where it is applied
       * (friends/notices.ts `requestNotice`). */
      op: "fr";
      n?: unknown;
    }
  | {
      /** Incoming message requests changed (#563): fetch them again. With
       * `n` a message request came in or the account's own was accepted
       * (GEL-242), checked as `fr`'s. */
      op: "mr";
      n?: unknown;
    }
  | {
      /** The signed-in user blocked or unblocked someone (#565). */
      op: "bl";
    }
  | {
      /** The signed-in user's nicknames changed (GEL-313): fetch them
       * again. */
      op: "nn";
    }
  | {
      /** Who may send the account message and friend requests changed
       * (GEL-320): fetch `/api/privacy` again. */
      op: "pv";
    }
  | {
      /** The account's themes changed on some device (GEL-220) and are at
       * revision `n` now. */
      op: "th";
      n: number;
    }
  | {
      /** The account arranged its servers anew on some device (GEL-189,
       * GEL-192): fetch the list again. */
      op: "so";
    }
  | {
      /** The account's scheduled messages changed (GEL-96): fetch them
       * again. */
      op: "sc";
    }
  | {
      /** The account's bookmarks changed (GEL-120): fetch them again. With
       * `n` the reminder of one is due, to be announced; its fields are
       * checked where it is applied (bookmarks/reminderNotices.ts). */
      op: "bm";
      n?: unknown;
    }
  | {
      /** Who announces the account's messages (GEL-125): the conversations
       * its clients show in front, and whether the desktop app (with its
       * notifications on) is connected. */
      op: "nf";
      front: string[];
      native: boolean;
    }
  | {
      /** Someone the account shares a DM with changed their profile
       * (GEL-278), or the account itself did on some device: then `u` is
       * the end of its status, `null` for none (GEL-111). Checked where it is
       * applied. */
      op: "pf";
      p: unknown;
      u?: unknown;
    }
  | {
      /** An operator published or removed the instance's notice (GEL-308):
       * fetch `/api/notice` again. Every socket of every account gets it. */
      op: "nt";
    }
  | {
      /** What waits for the operators changed (GEL-172): fetch
       * `/api/operator` again. Every socket of every operator gets it. */
      op: "oc";
    }
  | {
      /** The account's official messages from the operators changed
       * (GEL-191): fetch `/api/me/operator-messages` again. With `m` a new
       * one arrived, to announce like a direct message; `m` is checked
       * where it is applied. */
      op: "om";
      m?: unknown;
    }
  | {
      /** Someone reacted to one of the account's messages (GEL-231): a
       * notice to announce, at most one per message in ten minutes. Its
       * fields are checked where it is applied
       * (messages/reactionNotices.ts). */
      op: "rx";
      [field: string]: unknown;
    }
  | {
      /** With `n` someone rings the account into voice channel `c` of
       * server `s` (GEL-202); `n` is checked where it is applied
       * (voice/ring.ts). Without it the account answered on some device. */
      op: "rg";
      s: string;
      c: string;
      n?: unknown;
    }
  | {
      /** With `n` someone calls in conversation `c` (GEL-322); `n` is
       * checked where it is applied (voice/ring.ts). Without it the ring is
       * over: answered on some device, or the call ended. */
      op: "cr";
      c: string;
      n?: unknown;
    }
  | {
      /** How the ring of the account's own call in conversation `c` goes
       * (GEL-322), all of it each time; checked in voice/callRing.ts. */
      op: "cs";
      c: string;
      left?: unknown;
      people?: unknown;
    }
  | {
      /** News of a server event the account is going to (GEL-280); `n` is
       * checked where it is announced (events/notices.ts). */
      op: "ev";
      n: unknown;
    }
  | {
      /** The call moved to another device of the account (GEL-304), to
       * channel `c` of server `s`: this socket lost its seat. */
      op: "vm";
      s: string;
      c: string;
    }
  | {
      /** A moderator took this socket's seat in channel `c` of server `s`
       * (GEL-145): disconnected it, or with `to` moved it to that channel
       * of the same server. `r: "afk"`: nobody did, the server moved an
       * idle member to its AFK channel (GEL-198). `r: "call_closed"`: the
       * user may no longer be in the conversation's call (GEL-322). */
      op: "vr";
      s: string;
      c: string;
      to?: string;
      r?: string;
    }
  | {
      /** The forum posts the account follows changed (GEL-272): fetch the
       * unread rows again. */
      op: "fp";
    }
  | {
      /** Message `d` mentions the account in post `t` of forum `c`, which it
       * does not follow, or wakes one it follows (GEL-272). `d` is checked
       * where it is applied. */
      op: "mp";
      s: string;
      c: string;
      t: string;
      d: unknown;
      /** It names the account personally, not only through `@everyone` or
       * `@here`. */
      p: boolean;
    };

/** A conversation's new read position, as `PUT …/read` answers it. */
export type ReadSync = {
  channel_id: string;
  server_id: string | null;
  read_message_id: string | null;
  read_at: string | null;
  read_order: number | null;
  membership_at: string;
  latest_order: number | null;
  unread_count: number;
  mention_count: number;
  /** Moved back ("Als ungelesen markieren", "Rückgängig"; GEL-225): taken
   * as it is, also behind the position this window holds. */
  rewound?: boolean;
};

export type ServerFrame =
  | { op: "h" }
  | {
      op: "ok";
      s: string;
      c?: string;
      n: number;
      ep?: string;
      /** The server's version (v0.15, GEL-283). */
      v?: string;
    }
  | ChatEvent
  | SigEvent
  | { op: "gap"; s: string; c?: string; ep?: string }
  | { op: "resync" }
  | { op: "dm"; c: string }
  | ErrFrame
  | PresenceFrame
  | TypingFrame
  | PinFrame
  | PostFrame
  | VoiceStatusFrame
  | LivePreviewFrame
  | WhiteboardFrame
  | WhiteboardCursorFrame
  | AccountFrame;

export function topicKey(topic: Topic): string {
  return topic.c ? `c:${topic.c}` : `s:${topic.s}`;
}

export function encode(frame: ClientFrame): string {
  return JSON.stringify(frame);
}

export function decode(raw: string): ServerFrame | null {
  let value: unknown;
  try {
    value = JSON.parse(raw) as unknown;
  } catch {
    return null;
  }
  if (value === null || typeof value !== "object" || !("op" in value)) {
    return null;
  }
  const op = (value as { op: unknown }).op;
  if (
    op === "h" ||
    op === "ok" ||
    op === "e" ||
    op === "sig" ||
    op === "gap" ||
    op === "err" ||
    op === "p" ||
    op === "y" ||
    op === "pin" ||
    op === "vst" ||
    op === "lp" ||
    op === "wb" ||
    op === "wbc" ||
    op === "resync" ||
    op === "dm" ||
    op === "group" ||
    op === "ns" ||
    op === "ds" ||
    op === "rd" ||
    op === "lc" ||
    op === "tf" ||
    op === "pm" ||
    op === "jn" ||
    op === "jd" ||
    op === "ra" ||
    op === "ca" ||
    op === "jq" ||
    op === "fl" ||
    op === "rh" ||
    op === "fr" ||
    op === "mr" ||
    op === "bl" ||
    op === "nn" ||
    op === "pv" ||
    op === "th" ||
    op === "so" ||
    op === "sc" ||
    op === "bm" ||
    op === "nf" ||
    op === "pf" ||
    op === "nt" ||
    op === "oc" ||
    op === "om" ||
    op === "rx" ||
    op === "rg" ||
    op === "cr" ||
    op === "cs" ||
    op === "ev" ||
    op === "vm" ||
    op === "vr" ||
    op === "po" ||
    op === "fp" ||
    op === "mp"
  ) {
    if (op === "p") return presenceFrame(value as PresenceFrame);
    return value as ServerFrame;
  }
  return null;
}

/** Presence with every status one this client knows. */
function presenceFrame(frame: PresenceFrame): PresenceFrame {
  const known = { ...frame };
  if (frame.st !== undefined) known.st = presenceStatusOf(frame.st);
  if (Array.isArray(frame.snap))
    known.snap = frame.snap.map((entry) => ({
      ...entry,
      st: presenceStatusOf(entry.st),
    }));
  return known;
}

/** Subscribe frame for reconnect: include last seq so the server can fill the hole. */
export function resumeFrame(
  topic: Topic,
  lastSeq: number | undefined,
  epoch?: string,
): ClientFrame {
  if (lastSeq === undefined) {
    return { op: "s", s: topic.s, ...(topic.c ? { c: topic.c } : {}) };
  }
  return {
    op: "s",
    s: topic.s,
    ...(topic.c ? { c: topic.c } : {}),
    n: lastSeq,
    ...(epoch ? { ep: epoch } : {}),
  };
}

/** Keep the highest seq per topic; drop a frame the client already applied. */
export function nextCursor(
  current: number | undefined,
  incoming: number,
): { accept: boolean; cursor: number } {
  if (current !== undefined && incoming <= current) {
    return { accept: false, cursor: current };
  }
  return { accept: true, cursor: incoming };
}
