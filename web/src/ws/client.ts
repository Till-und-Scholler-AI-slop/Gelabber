// Browser stand-in for the native gateway: one socket per tab, session
// cookie on the handshake, heartbeat, and reconnect with last-seq resume
// so a blip is invisible and never doubles a message.

import {
  type AccountFrame,
  type ChatEvent,
  type ClientFrame,
  type ErrFrame,
  type LivePreviewFrame,
  type PresenceFrame,
  type ServerFrame,
  type SigEvent,
  type Topic,
  type PinFrame,
  type PostFrame,
  type TypingFrame,
  type VoiceStatusFrame,
  type WhiteboardCursorFrame,
  type WhiteboardFrame,
  decode,
  encode,
  nextCursor,
  resumeFrame,
  topicKey,
} from "./protocol.ts";
import { dropEarlyReads } from "../api/earlyReads.ts";
import { reportServerVersion } from "../serverVersion.ts";

/**
 * `limited`: the server closed a socket because the account has too many
 * open (`TOO_MANY_CONNECTIONS`). It lasts until the server sends a frame on
 * a socket, so a socket it accepts only to close does not count as open.
 */
export type GatewayStatus =
  "idle" | "connecting" | "open" | "reconnecting" | "limited";

/** What a socket event carries: `data` on a message, `code` and `reason`
 * on a close (`CloseEvent`). */
export type SocketEvent = { data?: string; code?: number; reason?: string };

export type SocketLike = {
  send(data: string): void;
  close(): void;
  addEventListener(
    type: "open" | "message" | "close" | "error",
    handler: (event: SocketEvent) => void,
  ): void;
  removeEventListener(
    type: "open" | "message" | "close" | "error",
    handler: (event: SocketEvent) => void,
  ): void;
};

/** The close code that says the session ended; the reason says why
 * (GEL-83, `docs/native/protocol-gateway.md` §1.5). */
export const SESSION_ENDED = 4401;

/** The close code that says the account has too many sockets open (GEL-541). */
export const TOO_MANY_CONNECTIONS = 4429;
/** How long a limited gateway waits before it tries again, before jitter. */
export const LIMITED_RETRY_MS = 30_000;

export type GatewayOptions = {
  url?: string;
  open?: (url: string) => SocketLike;
  heartbeatMs?: number;
  deadMs?: number;
  probeMs?: number;
  retryMs?: number;
  maxRetryMs?: number;
  now?: () => number;
};

const DEFAULT_HEARTBEAT_MS = 15_000;
const DEFAULT_DEAD_MS = 30_000;
/** How long an open socket has to answer once the network or the user came
 * back. */
const DEFAULT_PROBE_MS = 2_500;
const DEFAULT_RETRY_MS = 200;
const DEFAULT_MAX_RETRY_MS = 2_000;
/** How long the reads after a reconnect wait for the subscribes' answers. */
export const CATCH_UP_LIMIT_MS = 5_000;

/** The gateway's address. */
export function gatewayUrl(): string {
  const path = "/ws";
  if (typeof location === "undefined") {
    return path;
  }
  const proto = location.protocol === "https:" ? "wss" : "ws";
  return `${proto}://${location.host}${path}`;
}

/** Chromium's `navigator.connection`; `type` ("wifi", "cellular") only on
 * phones. */
type NetworkInfo = EventTarget & { type?: string };
const network = (): NetworkInfo | undefined =>
  typeof navigator === "undefined"
    ? undefined
    : (navigator as Navigator & { connection?: NetworkInfo }).connection;

export type GapRecovery = { topic: Topic; version: number };
export type TopicCursor = { ep?: string; n: number };

export class Gateway {
  private readonly opts: Required<
    Pick<
      GatewayOptions,
      "heartbeatMs" | "deadMs" | "probeMs" | "retryMs" | "maxRetryMs" | "now"
    >
  > &
    GatewayOptions;
  private socket: SocketLike | null = null;
  /** Drops listeners for the socket `open` most recently bound. */
  private detachLiveSocket: (() => void) | null = null;
  /** When the current socket opened; null while it is still connecting. */
  private openedAt: number | null = null;
  private desired = new Map<string, Topic>();
  private cursors = new Map<string, TopicCursor>();
  private gaps = new Map<
    string,
    GapRecovery & {
      ep?: string;
      cursor?: number;
      headKnown: boolean;
      reconciled: boolean;
    }
  >();
  private gapVersion = 0;
  private discoveredDms = new Set<string>();
  private resyncVersion = 0;
  private completedResync = 0;
  private retryAttempt = 0;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private heartbeatTimer: ReturnType<typeof setInterval> | null = null;
  private watchdogTimer: ReturnType<typeof setInterval> | null = null;
  /** Runs while an answer to `probe` is due. */
  private probeTimer: ReturnType<typeof setTimeout> | null = null;
  private networkType: string | undefined;
  private lastServerAt = 0;
  /** When a frame last came, on whichever socket: `lastServerAt` starts over
   * with each new one. */
  private heardAt = 0;
  private stopped = true;
  private inFront = false;
  private showing: string | null = null;
  /** Last explicit presence; idle is re-announced on a new or resynced socket. */
  private idle = false;
  /** Input or speech was reported while no socket took it (GEL-198). */
  private activityUnsent = false;
  /** Sockets that opened since the page loaded. */
  private connections = 0;
  /** A refused handshake was reported since the last socket that opened. */
  private refusedReported = false;
  private refusedListeners = new Set<() => void>();
  private freshListeners = new Set<(topic: Topic) => void>();
  /** Bumped by `resetSession` so a frame already in hand cannot fan out. */
  private epoch = 0;
  private eventListeners = new Set<(event: ChatEvent) => void>();
  private sigListeners = new Set<(event: SigEvent) => void>();
  private errListeners = new Set<(err: ErrFrame) => void>();
  private readyListeners = new Set<() => void>();
  private pathDoubtListeners = new Set<() => void>();
  /** After a reconnect: the topics the server has not answered yet. */
  private unanswered: Set<string> | null = null;
  private catchUpTimer: ReturnType<typeof setTimeout> | null = null;
  private caughtUpListeners = new Set<() => void>();
  private sessionEndedListeners = new Set<(reason: string) => void>();
  private gapListeners = new Set<(gap: Topic) => void>();
  private presenceListeners = new Set<(frame: PresenceFrame) => void>();
  private resyncListeners = new Set<() => void>();
  private dmListeners = new Set<(channelId: string) => void>();
  private accountListeners = new Set<(frame: AccountFrame) => void>();
  private typingListeners = new Set<(frame: TypingFrame) => void>();
  private pinListeners = new Set<(frame: PinFrame) => void>();
  private postListeners = new Set<(frame: PostFrame) => void>();
  private voiceStatusListeners = new Set<(frame: VoiceStatusFrame) => void>();
  private livePreviewListeners = new Set<(frame: LivePreviewFrame) => void>();
  private whiteboardListeners = new Set<
    (frame: WhiteboardFrame | WhiteboardCursorFrame) => void
  >();
  private statusListeners = new Set<(status: GatewayStatus) => void>();
  private currentStatus: GatewayStatus = "idle";

  constructor(opts: GatewayOptions = {}) {
    this.opts = {
      heartbeatMs: opts.heartbeatMs ?? DEFAULT_HEARTBEAT_MS,
      deadMs: opts.deadMs ?? DEFAULT_DEAD_MS,
      probeMs: opts.probeMs ?? DEFAULT_PROBE_MS,
      retryMs: opts.retryMs ?? DEFAULT_RETRY_MS,
      maxRetryMs: opts.maxRetryMs ?? DEFAULT_MAX_RETRY_MS,
      now: opts.now ?? Date.now,
      ...opts,
    };
  }

  get cursorsSnapshot(): ReadonlyMap<string, number> {
    return new Map([...this.cursors].map(([key, cursor]) => [key, cursor.n]));
  }

  get topicCursorsSnapshot(): ReadonlyMap<string, TopicCursor> {
    return new Map(
      [...this.cursors].map(([key, cursor]) => [key, { ...cursor }]),
    );
  }

  /** Gap heads become resume cursors only once REST recovery has succeeded. */
  gapRecoveries(): GapRecovery[] {
    return [...this.gaps.values()]
      .filter((gap) => !gap.reconciled)
      .map(({ topic, version }) => ({
        topic,
        version,
      }));
  }

  completeGap(recovery: GapRecovery): void {
    const key = topicKey(recovery.topic);
    const pending = this.gaps.get(key);
    if (!pending || pending.version !== recovery.version) return;
    pending.reconciled = true;
    this.finishGap(key);
  }

  private finishGap(key: string): void {
    const pending = this.gaps.get(key);
    if (
      !pending?.reconciled ||
      !pending.headKnown ||
      pending.cursor === undefined
    )
      return;
    this.cursors.set(key, { ep: pending.ep, n: pending.cursor });
    this.gaps.delete(key);
  }

  private markGap(topic: Topic, ep?: string, headKnown = false): void {
    const key = topicKey(topic);
    const previous = this.gaps.get(key);
    const current = this.cursors.get(key);
    const oldEpoch = previous?.ep ?? current?.ep;
    this.gaps.set(key, {
      topic: { s: topic.s, ...(topic.c ? { c: topic.c } : {}) },
      version: ++this.gapVersion,
      ep: ep ?? oldEpoch,
      cursor:
        ep && ep !== oldEpoch ? undefined : (previous?.cursor ?? current?.n),
      headKnown,
      reconciled: false,
    });
    const generation = this.epoch;
    for (const listener of this.gapListeners) {
      if (generation !== this.epoch) return;
      listener(topic);
    }
  }

  forgetTopic(key: string): void {
    this.setTopics(
      [...this.desired].filter(([id]) => id !== key).map(([, topic]) => topic),
    );
    this.cursors.delete(key);
    this.gaps.delete(key);
  }

  /** Whether every event of a topic from its cursor on comes here: the server
   * confirmed it and no gap is open. */
  follows(topic: Topic): boolean {
    const key = topicKey(topic);
    return (
      this.desired.has(key) && this.cursors.has(key) && !this.gaps.has(key)
    );
  }

  /** Private discovery is verified by REST before joining the topic union. */
  addTopic(topic: Topic): void {
    this.setTopics([...this.desired.values(), topic]);
  }

  dmDiscoveries(): string[] {
    return [...this.discoveredDms];
  }
  completeDm(channelId: string): void {
    this.discoveredDms.delete(channelId);
  }
  get pendingResync(): number | undefined {
    return this.resyncVersion !== this.completedResync
      ? this.resyncVersion
      : undefined;
  }
  completeResync(version: number | undefined): void {
    if (version === this.resyncVersion) this.completedResync = version;
  }

  /** The network changed, or the page is back after a silence: other
   * connections of this page may have died unnoticed too. */
  onPathDoubt(listener: () => void): () => void {
    this.pathDoubtListeners.add(listener);
    return () => {
      this.pathDoubtListeners.delete(listener);
    };
  }

  onResync(listener: () => void): () => void {
    this.resyncListeners.add(listener);
    return () => {
      this.resyncListeners.delete(listener);
    };
  }

  onAccount(listener: (frame: AccountFrame) => void): () => void {
    this.accountListeners.add(listener);
    return () => {
      this.accountListeners.delete(listener);
    };
  }

  onDm(listener: (channelId: string) => void): () => void {
    this.dmListeners.add(listener);
    return () => {
      this.dmListeners.delete(listener);
    };
  }

  onEvent(listener: (event: ChatEvent) => void): () => void {
    this.eventListeners.add(listener);
    return () => {
      this.eventListeners.delete(listener);
    };
  }

  onGap(listener: (gap: Topic) => void): () => void {
    this.gapListeners.add(listener);
    return () => {
      this.gapListeners.delete(listener);
    };
  }

  onSig(listener: (event: SigEvent) => void): () => void {
    this.sigListeners.add(listener);
    return () => {
      this.sigListeners.delete(listener);
    };
  }

  onErr(listener: (err: ErrFrame) => void): () => void {
    this.errListeners.add(listener);
    return () => {
      this.errListeners.delete(listener);
    };
  }

  onReady(listener: () => void): () => void {
    this.readyListeners.add(listener);
    return () => {
      this.readyListeners.delete(listener);
    };
  }

  /**
   * The moment to read again what a lost socket may have missed. After a
   * reconnect that is once the server answered every subscribe: everyone
   * reconnects at once to a restarted server, and reads sent beside the
   * subscribes hold back the live messages (GEL-1026). Such a read is newer
   * than the subscribes, so it misses nothing between the two. An answer that
   * never comes holds it up for at most `CATCH_UP_LIMIT_MS`, over all sockets
   * since the first one opened.
   */
  onCaughtUp(listener: () => void): () => void {
    this.caughtUpListeners.add(listener);
    return () => {
      this.caughtUpListeners.delete(listener);
    };
  }

  /** `onCaughtUp` is still to come for a socket that opened. */
  get catchingUp(): boolean {
    return this.unanswered !== null;
  }

  /**
   * The first acknowledgement of a topic subscribed without a cursor. Its
   * head may count an event a history read in flight did not see yet, and
   * nothing replays it, so that history is worth reading again.
   */
  onFresh(listener: (topic: Topic) => void): () => void {
    this.freshListeners.add(listener);
    return () => {
      this.freshListeners.delete(listener);
    };
  }

  /**
   * A socket closed before it opened, once per run of such failures: a 401
   * handshake looks the same, so the session is worth one check.
   */
  onRefused(listener: () => void): () => void {
    this.refusedListeners.add(listener);
    return () => {
      this.refusedListeners.delete(listener);
    };
  }

  /**
   * The server closed the socket because the session ended, with why
   * (`expired`, `signed_out`, …). The socket still reconnects: a cookie
   * that another sign-in in this browser replaced carries on.
   */
  onSessionEnded(listener: (reason: string) => void): () => void {
    this.sessionEndedListeners.add(listener);
    return () => {
      this.sessionEndedListeners.delete(listener);
    };
  }

  onPresence(listener: (frame: PresenceFrame) => void): () => void {
    this.presenceListeners.add(listener);
    return () => {
      this.presenceListeners.delete(listener);
    };
  }

  onTyping(listener: (frame: TypingFrame) => void): () => void {
    this.typingListeners.add(listener);
    return () => {
      this.typingListeners.delete(listener);
    };
  }

  onVoiceStatus(listener: (frame: VoiceStatusFrame) => void): () => void {
    this.voiceStatusListeners.add(listener);
    return () => {
      this.voiceStatusListeners.delete(listener);
    };
  }

  onLivePreview(listener: (frame: LivePreviewFrame) => void): () => void {
    this.livePreviewListeners.add(listener);
    return () => {
      this.livePreviewListeners.delete(listener);
    };
  }

  onWhiteboard(
    listener: (frame: WhiteboardFrame | WhiteboardCursorFrame) => void,
  ): () => void {
    this.whiteboardListeners.add(listener);
    return () => {
      this.whiteboardListeners.delete(listener);
    };
  }

  onPin(listener: (frame: PinFrame) => void): () => void {
    this.pinListeners.add(listener);
    return () => {
      this.pinListeners.delete(listener);
    };
  }

  onPost(listener: (frame: PostFrame) => void): () => void {
    this.postListeners.add(listener);
    return () => {
      this.postListeners.delete(listener);
    };
  }

  /** Send a frame on the live socket (signaling, subscribe, presence). */
  send(frame: ClientFrame): void {
    this.transmit(frame);
  }

  /** Whether the live socket took the frame. */
  private transmit(frame: ClientFrame): boolean {
    try {
      this.socket?.send(encode(frame));
      return this.socket !== null;
    } catch {
      // Closing / already gone — reconnect will resend.
      return false;
    }
  }

  /** `active`: input or speech on this device in the last seconds. */
  sendPresence(st: "o" | "i", active: boolean): void {
    this.idle = st === "i";
    if (!this.transmit({ op: "p", st, a: active }) && active)
      this.activityUnsent = true;
  }

  /** Whether this page is in front; kept across reconnects. */
  setInFront(on: boolean): void {
    if (on === this.inFront) return;
    this.inFront = on;
    this.sendFocus();
    // A window over the limit tries again when the user comes back to it,
    // perhaps after closing another.
    if (on && this.currentStatus === "limited" && !this.socket) this.open();
  }

  /** The conversation this page shows, said with its focus (GEL-125). */
  setShowing(channelId: string | null): void {
    if (channelId === this.showing) return;
    this.showing = channelId;
    if (this.inFront) this.sendFocus();
  }

  private sendFocus(): void {
    this.send(
      this.inFront && this.showing
        ? { op: "f", on: true, c: this.showing }
        : { op: "f", on: this.inFront },
    );
  }

  sendTyping(serverId: string, channelId: string, on: boolean): void {
    this.send({ op: "y", s: serverId, c: channelId, on });
  }

  /** Where the socket stands, for a notice that it dropped. */
  get status(): GatewayStatus {
    return this.currentStatus;
  }

  onStatus(listener: (status: GatewayStatus) => void): () => void {
    this.statusListeners.add(listener);
    return () => {
      this.statusListeners.delete(listener);
    };
  }

  /**
   * Nothing came from the server for as long as a silent socket counts as
   * dead, also across reconnects until the next frame: the network was away,
   * or the system paused the page. What only the old socket was told is lost.
   */
  silent(): boolean {
    return this.opts.now() - this.heardAt >= this.opts.deadMs;
  }

  private setStatus(status: GatewayStatus): void {
    this.currentStatus = status;
    for (const listener of this.statusListeners) listener(status);
  }

  start(): void {
    if (!this.stopped) {
      return;
    }
    this.stopped = false;
    this.retryAttempt = 0;
    if (typeof window !== "undefined")
      window.addEventListener("online", this.onOnline);
    if (typeof document !== "undefined")
      document.addEventListener("visibilitychange", this.onVisibility);
    this.networkType = network()?.type;
    network()?.addEventListener("change", this.onNetworkChange);
    this.open();
  }

  stop(): void {
    this.stopped = true;
    if (typeof window !== "undefined")
      window.removeEventListener("online", this.onOnline);
    if (typeof document !== "undefined")
      document.removeEventListener("visibilitychange", this.onVisibility);
    network()?.removeEventListener("change", this.onNetworkChange);
    this.clearTimers();
    this.endCatchUp();
    const socket = this.socket;
    this.unbindSocket();
    this.socket = null;
    socket?.close();
    this.setStatus("idle");
  }

  /**
   * Logout / account switch: unsubscribe, forget resume cursors, and close
   * the socket. The next `start` is a new session with no prior topics.
   */
  resetSession(): void {
    this.epoch += 1;
    this.desired.clear();
    this.cursors.clear();
    this.gaps.clear();
    this.discoveredDms.clear();
    this.completedResync = this.resyncVersion;
    this.idle = false;
    this.activityUnsent = false;
    this.refusedReported = false;
    this.stop();
  }

  /** Replace the subscribe set. Diffs against the last set and the live socket. */
  setTopics(topics: Topic[]): void {
    const next = new Map<string, Topic>();
    for (const topic of topics) {
      next.set(topicKey(topic), topic);
    }
    if (this.socket) {
      for (const [key, topic] of this.desired) {
        if (!next.has(key)) {
          this.send({
            op: "u",
            s: topic.s,
            ...(topic.c ? { c: topic.c } : {}),
          });
        }
      }
      for (const [key, topic] of next) {
        if (!this.desired.has(key)) {
          this.send(
            resumeFrame(
              topic,
              this.cursors.get(key)?.n,
              this.cursors.get(key)?.ep,
            ),
          );
        }
      }
    }
    this.desired = next;
    for (const key of this.unanswered ?? [])
      if (!next.has(key)) this.answered(key);
  }

  private open(): void {
    this.clearTimers();
    this.unbindSocket();
    if (this.currentStatus !== "limited")
      this.setStatus(this.retryAttempt === 0 ? "connecting" : "reconnecting");
    const url = this.opts.url ?? gatewayUrl();
    const socket = this.opts.open ? this.opts.open(url) : new WebSocket(url);
    this.socket = socket;
    this.openedAt = null;
    // The watchdog covers the handshake too: one that never answers is dropped.
    this.lastServerAt = this.opts.now();
    this.startWatchdog();
    // Captured here, not in `onFrame`: a close/open/message from the socket
    // we just replaced must not clear the new one or answer on it.
    const epoch = this.epoch;
    const live = () => this.socket === socket && this.epoch === epoch;
    const onOpen = () => {
      if (!live()) {
        detach();
        return;
      }
      dropEarlyReads();
      this.refusedReported = false;
      this.openedAt = this.opts.now();
      this.lastServerAt = this.openedAt;
      this.startHeartbeat();
      for (const [key, topic] of this.desired) {
        this.send(
          resumeFrame(
            topic,
            this.cursors.get(key)?.n,
            this.cursors.get(key)?.ep,
          ),
        );
      }
      if (this.inFront) this.sendFocus();
      // The server counts the subscribes above as activity.
      this.send({
        op: "p",
        st: this.idle ? "i" : "o",
        a: this.activityUnsent,
      });
      this.activityUnsent = false;
      // Over the limit the server accepts a socket only to close it; its
      // first frame says this one counts.
      if (this.currentStatus !== "limited") this.connected();
    };
    const onMessage = (event: { data?: string }) => {
      if (!live()) {
        detach();
        return;
      }
      if (typeof event.data !== "string") {
        return;
      }
      this.lastServerAt = this.opts.now();
      if (this.currentStatus === "limited") {
        this.connected();
        if (!live()) return;
      }
      this.heardAt = this.lastServerAt;
      const frame = decode(event.data);
      if (frame) {
        this.onFrame(frame);
        if (live() && (frame.op === "ok" || (frame.op === "err" && frame.s)))
          this.answered(topicKey({ s: frame.s!, c: frame.c }));
      }
    };
    const onClose = (event: SocketEvent) => {
      const still = live();
      detach();
      if (!still) return;
      if (event.code === SESSION_ENDED) {
        for (const listener of this.sessionEndedListeners) {
          listener(event.reason ?? "");
        }
      }
      this.socket = null;
      this.clearHeartbeat();
      const opened = this.openedAt !== null;
      this.resetBackoffIfHealthy();
      if (!this.stopped) {
        if (event.code === TOO_MANY_CONNECTIONS) this.setStatus("limited");
        this.scheduleReconnect();
      }
      if (!opened && !this.refusedReported) {
        this.refusedReported = true;
        for (const listener of this.refusedListeners) listener();
      }
    };
    const detach = () => {
      socket.removeEventListener("open", onOpen);
      socket.removeEventListener("message", onMessage);
      socket.removeEventListener("close", onClose);
      if (this.detachLiveSocket === detach) {
        this.detachLiveSocket = null;
      }
    };

    socket.addEventListener("open", onOpen);
    socket.addEventListener("message", onMessage);
    socket.addEventListener("close", onClose);
    this.detachLiveSocket = detach;
  }

  /** Whether an earlier socket was lost, and events with it. */
  get reconnected(): boolean {
    return this.connections > 1;
  }

  private connected(): void {
    this.connections++;
    this.setStatus("open");
    const waits = this.reconnected && this.desired.size > 0;
    if (waits) {
      this.unanswered = new Set(this.desired.keys());
      this.catchUpTimer ??= setTimeout(this.caughtUp, CATCH_UP_LIMIT_MS);
    }
    for (const listener of this.readyListeners) {
      listener();
    }
    if (!waits) this.caughtUp();
  }

  private answered(key: string): void {
    if (this.unanswered?.delete(key) && this.unanswered.size === 0)
      this.caughtUp();
  }

  private readonly caughtUp = (): void => {
    this.endCatchUp();
    for (const listener of this.caughtUpListeners) listener();
  };

  private endCatchUp(): void {
    this.unanswered = null;
    if (this.catchUpTimer) clearTimeout(this.catchUpTimer);
    this.catchUpTimer = null;
  }

  /**
   * Only a socket that stayed up for a heartbeat interval resets the
   * backoff. One the server closes right after it opens (a subscribe write
   * failing while Postgres struggles) is a failed attempt, or every client
   * would reconnect and refetch in a tight loop.
   */
  private resetBackoffIfHealthy(): void {
    if (
      this.openedAt !== null &&
      this.opts.now() - this.openedAt >= this.opts.heartbeatMs
    ) {
      this.retryAttempt = 0;
    }
  }

  private unbindSocket(): void {
    this.detachLiveSocket?.();
    this.detachLiveSocket = null;
  }

  private onFrame(frame: ServerFrame): void {
    const epoch = this.epoch;
    const alive = () => epoch === this.epoch;
    switch (frame.op) {
      case "h":
        this.send({ op: "h" });
        return;
      case "ok": {
        reportServerVersion(frame.v);
        const key = topicKey(frame);
        const current = this.gaps.get(key) ?? this.cursors.get(key);
        if (frame.ep && current && frame.ep !== current.ep) {
          this.markGap(frame, frame.ep);
          if (!alive()) return;
        }
        const gap = this.gaps.get(key);
        if (gap) {
          gap.ep = frame.ep ?? gap.ep;
          gap.cursor = Math.max(gap.cursor ?? 0, frame.n);
          gap.headKnown = true;
          this.finishGap(key);
          return;
        }
        const old = this.cursors.get(key);
        if (!old || frame.n > old.n || (frame.ep && !old.ep))
          this.cursors.set(key, { ep: frame.ep ?? old?.ep, n: frame.n });
        if (!old) {
          const topic = { s: frame.s, ...(frame.c ? { c: frame.c } : {}) };
          for (const listener of this.freshListeners) {
            if (!alive()) return;
            listener(topic);
          }
        }
        return;
      }
      case "e": {
        const key = topicKey(frame);
        const current = this.gaps.get(key) ?? this.cursors.get(key);
        if (frame.ep && current && frame.ep !== current.ep) {
          this.markGap(frame, frame.ep, true);
          if (!alive()) return;
        }
        const gap = this.gaps.get(key);
        const { accept, cursor } = nextCursor(
          gap ? gap.cursor : this.cursors.get(key)?.n,
          frame.n,
        );
        // After an epoch reset, the old transport number is irrelevant.
        const newEpoch = frame.ep && frame.ep !== this.cursors.get(key)?.ep;
        const result =
          gap && newEpoch && gap.cursor === undefined
            ? { accept: true, cursor: frame.n }
            : { accept, cursor };
        if (gap) {
          gap.cursor = result.cursor;
          gap.ep = frame.ep ?? gap.ep;
          // Live delivery may announce an epoch with gap + e rather than a
          // subscribe acknowledgement. The event itself is a current head.
          gap.headKnown = true;
          this.finishGap(key);
        } else
          this.cursors.set(key, {
            ep: frame.ep ?? this.cursors.get(key)?.ep,
            n: result.cursor,
          });
        if (result.accept) {
          for (const listener of this.eventListeners) {
            if (!alive()) return;
            listener(frame);
          }
        }
        return;
      }
      case "sig":
        for (const listener of this.sigListeners) {
          if (!alive()) return;
          listener(frame);
        }
        return;
      case "gap":
        this.markGap(frame, frame.ep);
        // The announced head may be below our cursor even in the same epoch.
        if (alive()) this.gaps.get(topicKey(frame))!.cursor = undefined;
        return;
      case "resync": {
        this.resyncVersion++;
        // Even a socket with no known topic must rediscover membership/DMs.
        for (const [key, topic] of this.desired) {
          this.markGap(topic, this.cursors.get(key)?.ep);
          if (!alive()) return;
          this.send(
            resumeFrame(
              topic,
              this.cursors.get(key)?.n,
              this.cursors.get(key)?.ep,
            ),
          );
        }
        if (this.idle) this.send({ op: "p", st: "i" });
        for (const listener of this.resyncListeners) {
          if (!alive()) return;
          listener();
        }
        return;
      }
      case "dm":
        if (typeof frame.c !== "string" || !frame.c) return;
        this.discoveredDms.add(frame.c);
        for (const listener of this.dmListeners) {
          if (!alive()) return;
          listener(frame.c);
        }
        return;
      case "group":
      case "ns":
      case "ds":
      case "rd":
      case "lc":
      case "tf":
      case "pm":
      case "jn":
      case "jd":
      case "ra":
      case "ca":
      case "jq":
      case "fl":
      case "rh":
      case "fr":
      case "mr":
      case "bl":
      case "nn":
      case "pv":
      case "th":
      case "so":
      case "sc":
      case "bm":
      case "nf":
      case "pf":
      case "nt":
      case "oc":
      case "om":
      case "rx":
      case "rg":
      case "cr":
      case "cs":
      case "ev":
      case "vm":
      case "vr":
      case "fp":
      case "mp":
        for (const listener of this.accountListeners) {
          if (!alive()) return;
          listener(frame);
        }
        return;
      case "p":
        for (const listener of this.presenceListeners) {
          if (!alive()) return;
          listener(frame);
        }
        return;
      case "y":
        for (const listener of this.typingListeners) {
          if (!alive()) return;
          listener(frame);
        }
        return;
      case "pin":
        for (const listener of this.pinListeners) {
          if (!alive()) return;
          listener(frame);
        }
        return;
      case "po":
        for (const listener of this.postListeners) {
          if (!alive()) return;
          listener(frame);
        }
        return;
      case "vst":
        for (const listener of this.voiceStatusListeners) {
          if (!alive()) return;
          listener(frame);
        }
        return;
      case "lp":
        for (const listener of this.livePreviewListeners) {
          if (!alive()) return;
          listener(frame);
        }
        return;
      case "wb":
      case "wbc":
        for (const listener of this.whiteboardListeners) {
          if (!alive()) return;
          listener(frame);
        }
        return;
      case "err":
        if (this.probeTimer && frame.e === "bad_request" && !frame.s) {
          this.clearProbe();
          return;
        }
        for (const listener of this.errListeners) {
          if (!alive()) return;
          listener(frame);
        }
        return;
    }
  }

  private startHeartbeat(): void {
    if (this.heartbeatTimer) clearInterval(this.heartbeatTimer);
    this.heartbeatTimer = setInterval(() => {
      this.send({ op: "h" });
    }, this.opts.heartbeatMs);
  }

  private startWatchdog(): void {
    if (this.watchdogTimer) clearInterval(this.watchdogTimer);
    this.watchdogTimer = setInterval(
      () => {
        if (this.opts.now() - this.lastServerAt >= this.opts.deadMs) {
          this.dropSocket();
        }
      },
      Math.min(1_000, this.opts.heartbeatMs),
    );
  }

  /**
   * Gives up on the current socket without waiting for its `close`: on a
   * black-holed path the closing handshake can take a minute to fail.
   */
  private dropSocket(): void {
    const socket = this.socket;
    this.resetBackoffIfHealthy();
    this.unbindSocket();
    this.socket = null;
    this.clearHeartbeat();
    try {
      socket?.close();
    } catch {
      // Already gone.
    }
    if (!this.stopped) this.scheduleReconnect();
  }

  /** Back online: a socket still waiting to (re)connect tries now, an open
   * one has to show that it survived. */
  private readonly onOnline = (): void => {
    this.doubtPath();
    if (this.currentStatus !== "open") this.reconnect();
  };

  private doubtPath(): void {
    for (const listener of this.pathDoubtListeners) listener();
    this.check();
  }

  /** An open socket has to show that it still works. */
  check(): void {
    if (this.currentStatus === "open") this.probe();
  }

  /** Back in the app: the connection may have died unnoticed. One that spoke,
   * or an attempt that began, within `probeMs` is left alone: neither quick
   * tab switches nor a server that is just restarting get more traffic. */
  private readonly onVisibility = (): void => {
    if (document.visibilityState !== "visible") return;
    if (this.opts.now() - this.lastServerAt >= this.opts.probeMs)
      this.onOnline();
  };

  /** From Wi-Fi to mobile without a moment offline, which `online` does not
   * tell. `change` also comes with every new estimate of the speed. */
  private readonly onNetworkChange = (): void => {
    const type = network()?.type;
    if (type === this.networkType) return;
    this.networkType = type;
    this.doubtPath();
  };

  /**
   * A socket whose network went away still looks open. One that stays silent
   * for `probeMs` is replaced; one that works is left alone. One probe at a
   * time, so a flapping network neither piles them up nor moves the deadline.
   */
  private probe(): void {
    if (this.probeTimer) return;
    this.send({ op: "?" });
    this.probeTimer = setTimeout(() => {
      this.probeTimer = null;
      if (this.opts.now() - this.lastServerAt >= this.opts.probeMs)
        this.dropSocket();
      // Other frames came: a busy line, or what had arrived before the
      // network went.
      else this.probe();
    }, this.opts.probeMs);
  }

  private clearProbe(): void {
    if (this.probeTimer) clearTimeout(this.probeTimer);
    this.probeTimer = null;
  }

  /** A new socket now, without waiting for the old one's deadline or for the
   * backoff. */
  reconnect(): void {
    if (this.stopped) return;
    const socket = this.socket;
    this.unbindSocket();
    this.socket = null;
    try {
      socket?.close();
    } catch {
      // Already gone.
    }
    this.open();
  }

  private scheduleReconnect(): void {
    // First drop (of a session, or of a socket that stayed up): reconnect
    // on the next turn so the close handler can finish. After that,
    // exponential backoff (capped) — still short — jittered to 50–100 %,
    // so clients dropped together do not retry together. Over the limit,
    // a long wait: a slot frees only when the user closes a window.
    const jittered = (ms: number) =>
      Math.round(ms * (0.5 + Math.random() * 0.5));
    let delay: number;
    if (this.currentStatus === "limited") {
      delay = jittered(LIMITED_RETRY_MS);
    } else {
      this.setStatus("reconnecting");
      delay =
        this.retryAttempt === 0
          ? 0
          : jittered(
              Math.min(
                this.opts.maxRetryMs,
                this.opts.retryMs * 2 ** (this.retryAttempt - 1),
              ),
            );
    }
    this.retryAttempt += 1;
    this.reconnectTimer = setTimeout(() => {
      if (!this.stopped) {
        this.open();
      }
    }, delay);
  }

  private clearHeartbeat(): void {
    this.clearProbe();
    if (this.heartbeatTimer) {
      clearInterval(this.heartbeatTimer);
      this.heartbeatTimer = null;
    }
    if (this.watchdogTimer) {
      clearInterval(this.watchdogTimer);
      this.watchdogTimer = null;
    }
  }

  private clearTimers(): void {
    this.clearHeartbeat();
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
  }
}

let singleton: Gateway | null = null;

export function getGateway(): Gateway {
  singleton ??= new Gateway();
  return singleton;
}

/** Tests / logout: drop the process-wide socket. */
export function resetGatewayForTests(): void {
  singleton?.stop();
  singleton = null;
}
