// Rings into a voice channel (GEL-202): someone in the call asks this
// account to come. The notice stays for two minutes with "Beitreten" and
// "Später", whatever the toasts' switch says, as it is meant for one
// person; on "Nicht stören" or with the server muted it comes alone, with
// no sound and no system notification (the server says so with `q`).

import { create } from "zustand";

import { translate } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { conversationPath, RING_FRAGMENT } from "../messages/notify.ts";
import { memberPicture } from "../people/displayName.ts";
import type { MessageNotification } from "../pwa/notifications.ts";
import type { ServerDetail } from "../servers/types.ts";
import type { AccountFrame } from "../ws/protocol.ts";

/** How long the notice stays; `EVERY` in backend/api/src/servers/ring.rs. */
export const RING_MS = 120_000;

export type Caller = { id: string; name: string; avatar_url: string | null };

export type Ring = {
  /** The ring's id and time, which its push carries as well. */
  id: string;
  at: string;
  from: Caller;
  serverId: string;
  serverName: string;
  channelId: string;
  channelName: string;
};

/** What `n` of an `rg` frame says; `null` for a malformed one. */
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

/** The notices, one per voice channel: whoever rings last stands for it. */
export const useRings = create<{
  rings: readonly Ring[];
  /** "Beitreten" (`join`) or "Später" (useRingNotices.ts). */
  answer: (ring: Ring, join: boolean) => void;
}>(() => ({ rings: [], answer: () => {} }));

export type RingDeps = {
  me: string;
  server: (serverId: string) => Promise<ServerDetail>;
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
    announcedElsewhere: (channelId: string) => boolean;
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
};

export type Rings = {
  handle: (frame: Extract<AccountFrame, { op: "rg" }>) => Promise<void>;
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

  const close = (channelId: string) => {
    latest.delete(channelId);
    clearTimeout(timers.get(channelId));
    timers.delete(channelId);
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
    close(ring.channelId);
    deps.answer(ring.channelId);
    if (join) deps.join(ring);
  };

  const announce = (ring: Ring) => {
    const device = deps.device();
    const elsewhere = device.announcedElsewhere(ring.channelId);
    // On a phone in the background the system notification sounds.
    if (!elsewhere && !device.deafened && !(device.mobile && device.hidden))
      deps.sound();
    if (elsewhere || !device.desktop || (!device.hidden && device.focused))
      return;
    deps.notify(
      {
        ...ringText(ring, device.hideContent),
        channelId: ring.channelId,
        messageId: ring.id,
        createdAt: ring.at,
        path: `${conversationPath(false, ring.serverId, ring.channelId)}#${RING_FRAGMENT}`,
        user: deps.me,
        icon: ring.from.avatar_url,
      },
      () => answer(ring, true),
    );
  };

  return {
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
      const ring: Ring = {
        ...rest,
        from: caller ? { ...from, avatar_url: memberPicture(caller) } : from,
        serverId,
        serverName: server.name,
        channelId,
        channelName: channel.name,
      };
      useRings.setState(({ rings }) => ({
        rings: [...rings.filter((row) => row.channelId !== channelId), ring],
      }));
      clearTimeout(timers.get(channelId));
      timers.set(
        channelId,
        setTimeout(() => close(channelId), RING_MS),
      );
      if (!quiet) announce(ring);
    },
    answer,
    seated() {
      for (const { serverId, channelId } of useRings.getState().rings) {
        const seat = deps.inside(serverId, channelId);
        if (!seat) continue;
        close(channelId);
        if (seat === "here") deps.answer(channelId);
      }
    },
    stop() {
      for (const { channelId } of useRings.getState().rings) close(channelId);
      latest.clear();
    },
  };
}

/** Title and text of the system notification, as the server's push says
 * them (`deliver_ring` in backend/api/src/push/voice.rs). */
function ringText(
  { from, serverName, channelName }: Ring,
  hideContent: boolean,
): Pick<MessageNotification, "title" | "body"> {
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
