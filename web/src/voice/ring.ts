// Rings into a voice channel (GEL-202): someone in the call asks this
// account to come. The notice stays for two minutes with "Beitreten" and
// "Später", whatever the toasts' switch says, as it is meant for one
// person; on "Nicht stören" or with the server muted it comes alone, with
// no sound and no system notification (the server says so with `q`).
//
// And the calls of direct messages and groups (GEL-322): "Annehmen" and
// "Ablehnen" for as long as the server rings, with the sound over and over.
// Such a ring names the conversation as its server and its channel.

import { create } from "zustand";

import { translate } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import {
  conversationPath,
  isDmTopic,
  RING_FRAGMENT,
} from "../messages/notify.ts";
import { memberPicture } from "../people/displayName.ts";
import type { MessageNotification } from "../pwa/notifications.ts";
import type { ServerDetail } from "../servers/types.ts";
import type { AccountFrame } from "../ws/protocol.ts";

/** How long the notice stays; `EVERY` in backend/api/src/servers/ring.rs. */
export const RING_MS = 120_000;
/** How long a call rings; `RING` in backend/api/src/dms/calls.rs. */
export const CALL_RING_MS = 30_000;
/** How often a call sounds: not before the window that played the cue lets
 * go of it (`CUE_GAP_MS` in pwa/notifications.ts). */
export const CALL_SOUND_MS = 6_000;

export type Caller = { id: string; name: string; avatar_url: string | null };

export type Ring = {
  /** The ring's id and time, which its push carries as well. */
  id: string;
  at: string;
  from: Caller;
  serverId: string;
  /** The server's name, the group's for its call, empty for a direct
   * message's. */
  serverName: string;
  channelId: string;
  /** The voice channel's name, or the conversation's. */
  channelName: string;
};

/** A call in a direct message or a group, not a ring into a voice channel. */
export const isCallRing = (ring: Ring): boolean =>
  isDmTopic(ring.serverId, ring.channelId);

/** What `n` of an `rg` or `cr` frame says; `null` for a malformed one. */
export function ringNotice(
  n: unknown,
): (Pick<Ring, "id" | "at" | "from"> & { quiet: boolean }) | null {
  if (n === null || typeof n !== "object") return null;
  const { id, at, u, q } = n as Record<string, unknown>;
  if (typeof id !== "string" || typeof at !== "string") return null;
  if (u === null || typeof u !== "object") return null;
  const from = u as Record<string, unknown>;
  if (typeof from.id !== "string" || typeof from.name !== "string") return null;
  return {
    id,
    at,
    quiet: q === true,
    from: {
      id: from.id,
      name: from.name,
      avatar_url: typeof from.avatar_url === "string" ? from.avatar_url : null,
    },
  };
}

/** The notices, one per voice channel or conversation: whoever rings last
 * stands for it. */
export const useRings = create<{
  rings: readonly Ring[];
  /** "Beitreten" and "Annehmen" (`join`), or "Später" and "Ablehnen"
   * (useRingNotices.ts). */
  answer: (ring: Ring, join: boolean) => void;
}>(() => ({ rings: [], answer: () => {} }));

export type RingDeps = {
  me: string;
  server: (serverId: string) => Promise<ServerDetail>;
  /** The conversation someone calls in, by the name the user sees. */
  conversation: (
    channelId: string,
  ) => Promise<{ kind: "dm" | "group"; name: string }>;
  /** Where the account sits in the voice channel: in this window's call,
   * or on another device. */
  inside: (serverId: string, channelId: string) => "here" | "elsewhere" | null;
  device: () => {
    /** The `desktopNotify` switch. */
    desktop: boolean;
    hidden: boolean;
    focused: boolean;
    mobile: boolean;
    deafened: boolean;
    hideContent: boolean;
    /** Another client announces it (pwa/notifiers.ts). */
    announcedElsewhere: (channelId: string) => "viewed" | "native" | null;
  };
  /** The account of the listener is still signed in. */
  holds: () => boolean;
  notify: (notification: MessageNotification, onClick: () => void) => unknown;
  withdraw: (of: {
    user: string;
    channelId: string;
    messageId: string;
  }) => unknown;
  sound: () => void;
  /** Takes the user into the call. */
  join: (ring: Ring) => void;
  /** Tells the server, and so the account's other devices. */
  answer: (channelId: string) => unknown;
  /** Takes the user into the call of a conversation and tells the server.
   * `taken` closes the notice, once no question is open any more. */
  accept: (ring: Ring, taken: () => void) => void;
  /** Tells the server, the caller and the account's other devices. */
  decline: (channelId: string) => unknown;
};

export type Rings = {
  handle: (frame: Extract<AccountFrame, { op: "rg" }>) => Promise<void>;
  /** A call in a conversation (GEL-322). */
  handleCall: (frame: Extract<AccountFrame, { op: "cr" }>) => Promise<void>;
  answer: (ring: Ring, join: boolean) => void;
  /** Closes the notices of the channels the account sits in by now; one it
   * joined in this window is answered with that. */
  seated: () => void;
  /** Closes all of them. */
  stop: () => void;
};

export function createRings(deps: RingDeps): Rings {
  /** The ring each channel's frame named last: a server that is still
   * loading must not bring back a notice that is over. */
  const latest = new Map<string, string>();
  const timers = new Map<string, ReturnType<typeof setTimeout>>();
  /** The calls that sound. */
  const sounding = new Map<string, ReturnType<typeof setInterval>>();

  const quieten = (channelId: string) => {
    clearInterval(sounding.get(channelId));
    sounding.delete(channelId);
  };

  const close = (channelId: string) => {
    latest.delete(channelId);
    clearTimeout(timers.get(channelId));
    timers.delete(channelId);
    quieten(channelId);
    const ring = useRings
      .getState()
      .rings.find((row) => row.channelId === channelId);
    if (!ring) return;
    useRings.setState(({ rings }) => ({
      rings: rings.filter((row) => row !== ring),
    }));
    deps.withdraw({ user: deps.me, channelId, messageId: ring.id });
  };

  const answer = (ring: Ring, join: boolean) => {
    if (isCallRing(ring)) {
      // Asked first whether to leave a running call, the user can still
      // decline this one.
      if (join) {
        quieten(ring.channelId);
        deps.accept(ring, () => close(ring.channelId));
        return;
      }
      close(ring.channelId);
      deps.decline(ring.channelId);
      return;
    }
    close(ring.channelId);
    deps.answer(ring.channelId);
    if (join) deps.join(ring);
  };

  /** Whether another client announces `ring`. A call rings on every device;
   * only the desktop app beside this browser takes it over. */
  const announcedElsewhere = (ring: Ring) => {
    const by = deps.device().announcedElsewhere(ring.channelId);
    return isCallRing(ring) ? by === "native" : by !== null;
  };

  const sound = (ring: Ring) => {
    const device = deps.device();
    // On a phone in the background the system notification sounds.
    if (
      !announcedElsewhere(ring) &&
      !device.deafened &&
      !(device.mobile && device.hidden)
    )
      deps.sound();
  };

  const announce = (ring: Ring) => {
    const device = deps.device();
    const elsewhere = announcedElsewhere(ring);
    sound(ring);
    if (isCallRing(ring))
      sounding.set(
        ring.channelId,
        setInterval(() => sound(ring), CALL_SOUND_MS),
      );
    if (elsewhere || !device.desktop || (!device.hidden && device.focused))
      return;
    deps.notify(
      {
        ...ringText(ring, device.hideContent),
        channelId: ring.channelId,
        messageId: ring.id,
        createdAt: ring.at,
        path: `${conversationPath(isCallRing(ring), ring.serverId, ring.channelId)}#${RING_FRAGMENT}`,
        user: deps.me,
        icon: ring.from.avatar_url,
      },
      () => answer(ring, true),
    );
  };

  const show = (ring: Ring, quiet: boolean, lasts: number) => {
    const { channelId } = ring;
    useRings.setState(({ rings }) => ({
      rings: [...rings.filter((row) => row.channelId !== channelId), ring],
    }));
    clearTimeout(timers.get(channelId));
    quieten(channelId);
    timers.set(
      channelId,
      setTimeout(() => close(channelId), lasts),
    );
    if (!quiet) announce(ring);
  };

  return {
    async handleCall(frame) {
      if (typeof frame.c !== "string") return;
      const channelId = frame.c;
      const notice = ringNotice(frame.n);
      if (!notice) {
        if (frame.n === undefined) close(channelId);
        return;
      }
      const received = Date.now();
      latest.set(channelId, notice.id);
      const { quiet, from, ...rest } = notice;
      // It rings also where the conversation cannot be read right now.
      const { kind, name } = await deps
        .conversation(channelId)
        .catch(() => ({ kind: "dm" as const, name: from.name }));
      const left = CALL_RING_MS - (Date.now() - received);
      if (
        left <= 0 ||
        latest.get(channelId) !== notice.id ||
        !deps.holds() ||
        deps.inside(channelId, channelId)
      )
        return;
      show(
        {
          ...rest,
          from: kind === "dm" ? { ...from, name } : from,
          serverId: channelId,
          serverName: kind === "dm" ? "" : name,
          channelId,
          channelName: name,
        },
        quiet,
        left,
      );
    },
    async handle(frame) {
      if (typeof frame.s !== "string" || typeof frame.c !== "string") return;
      const { s: serverId, c: channelId } = frame;
      const notice = ringNotice(frame.n);
      if (!notice) {
        if (frame.n === undefined) close(channelId);
        return;
      }
      latest.set(channelId, notice.id);
      const server = await deps.server(serverId).catch(() => null);
      const channel = server?.channels.find((row) => row.id === channelId);
      if (
        !server ||
        !channel ||
        latest.get(channelId) !== notice.id ||
        !deps.holds() ||
        deps.inside(serverId, channelId)
      )
        return;
      const { quiet, from, ...rest } = notice;
      const caller = server.members.find((row) => row.user_id === from.id);
      show(
        {
          ...rest,
          from: caller ? { ...from, avatar_url: memberPicture(caller) } : from,
          serverId,
          serverName: server.name,
          channelId,
          channelName: channel.name,
        },
        quiet,
        RING_MS,
      );
    },
    answer,
    seated() {
      for (const ring of useRings.getState().rings) {
        const { serverId, channelId } = ring;
        const seat = deps.inside(serverId, channelId);
        if (!seat) continue;
        close(channelId);
        // The server answers a call's ring with the join itself.
        if (seat === "here" && !isCallRing(ring)) deps.answer(channelId);
      }
    },
    stop() {
      for (const { channelId } of useRings.getState().rings) close(channelId);
      latest.clear();
    },
  };
}

/** Title and text of the system notification, as the server's push says
 * them (`Called` in backend/api/src/push/voice.rs). */
function ringText(
  ring: Ring,
  hideContent: boolean,
): Pick<MessageNotification, "title" | "body"> {
  const { from, serverName, channelName } = ring;
  if (isCallRing(ring))
    return {
      title: translate(voice, "call.incoming", { name: from.name }),
      body: hideContent ? "" : serverName,
    };
  if (hideContent)
    return {
      title: translate(voice, "ring.noticeHidden", { name: from.name }),
      body: "",
    };
  return {
    title: `${from.name} · ${serverName}`,
    body: translate(voice, "ring.notice", {
      name: from.name,
      channel: channelName,
    }),
  };
}
