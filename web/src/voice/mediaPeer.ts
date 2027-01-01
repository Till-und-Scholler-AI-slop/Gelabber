import {
  MediaError,
  MEDIA_VERSION,
  type MediaClientFrame,
  type MediaMethod,
  type MediaRequests,
  type MediaResults,
  type MediaServerFrame,
  type MediaSocket,
  uuid,
} from "./media.ts";
import type { MediaConnection } from "./mediasoupConnection.ts";

const OUTBOUND_CAP = 64;
export const MEDIA_REQUEST_DEADLINE_MS = 10_000;
/** How long a connection in doubt may bring nothing at all before its socket is
 * given up; twice the last answer's round trip where that is more. A line whose
 * round trip grows to 5 s all at once is silent for 2.5 s. */
export const MEDIA_PROBE_MS = 3_000;
/** How often the connection is looked at meanwhile. */
const PROBE_LOOK_MS = 500;

/** Rebuilds of a seat that never connected in this join: about 16 s. */
const NEW_SEAT_ATTEMPTS = 7;
/** How long a seat that connected in this join keeps being rebuilt after it
 * failed (GEL-290): a call outlasts a router restart or a train tunnel. */
export const LOST_SEAT_BUDGET_MS = 180_000;
/** A lost seat is tried every second for this long, which outlasts a restart
 * of the media server, and less often after that. */
export const QUICK_RETRY_MS = 15_000;

export type RetryOptions = {
  /** The seat connected in this join: keep trying for `LOST_SEAT_BUDGET_MS`
   * instead of `NEW_SEAT_ATTEMPTS` times. */
  patient?: boolean;
  /** Try now instead of after the backoff: the way back just opened. */
  now?: boolean;
};

export class MediaRetry {
  private timer: ReturnType<typeof setTimeout> | null = null;
  private attempts = 0;
  /** When this run of failures began; `null` while nothing failed. */
  private since: number | null = null;

  /** `random` spreads the delays, in [0, 1). */
  constructor(private readonly random: () => number = Math.random) {}

  get active(): boolean {
    return this.attempts > 0;
  }

  cancel(reset = true): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      // A try that never ran does not lengthen the pauses.
      this.attempts--;
    }
    this.timer = null;
    if (!reset) return;
    this.attempts = 0;
    this.since = null;
  }

  schedule(
    retry: () => void,
    exhausted: () => void,
    { patient = false, now = false }: RetryOptions = {},
  ): void {
    if (this.timer !== null) {
      if (!now) return;
      this.cancel(false);
    }
    this.since ??= Date.now();
    const lostFor = Date.now() - this.since;
    if (
      patient
        ? lostFor >= LOST_SEAT_BUDGET_MS
        : this.attempts >= NEW_SEAT_ATTEMPTS
    ) {
      exhausted();
      return;
    }
    const longest = patient && lostFor < QUICK_RETRY_MS ? 1000 : 4000;
    const base = Math.min(250 * 2 ** this.attempts++, longest);
    const delay = now ? 0 : base * (0.8 + this.random() * 0.4);
    this.timer = setTimeout(() => {
      this.timer = null;
      retry();
    }, delay);
  }
}

type PendingRequest = {
  resolve(value: unknown): void;
  reject(error: Error): void;
  timer: ReturnType<typeof setTimeout>;
  deadline: number;
  askedAt: number;
};

/** A connection whose path is in doubt. */
type Probe = {
  /** The newest question and when it was asked. */
  id: number;
  askedAt: number;
  /** The path came in doubt again: the next look asks once more. */
  again: boolean;
  /** How long nothing came, neither on the socket nor as media. */
  silentMs: number;
  /** When the connection was looked at last. */
  lookedAt: number;
  /** The media bytes received by then; `null` before the first count. */
  received: number | null;
  timer: ReturnType<typeof setTimeout>;
};

/** Each seat/watch owns its correlated socket, SDK connection and generation. */
export class MediaPeer {
  connection: MediaConnection | null = null;
  socket: MediaSocket | null = null;
  generation = 0;
  accepted = false;
  serverGeneration: string | null = null;
  private nextId = 1;
  private pending = new Map<number, PendingRequest>();
  private unbind: (() => void) | null = null;
  private unbindClose: (() => void) | null = null;
  private transportLive = false;
  private probing: Probe | null = null;
  /** How long the newest answer took. */
  private roundTripMs = 0;

  /**
   * The network changed, or ICE lost its path: a socket whose network went
   * away still looks open. One that stays silent is closed, which rebuilds the
   * seat; `onDead` runs right before. One that answers is left alone, and so
   * is one on a slow line for as long as sound or a picture arrives.
   */
  probe(onDead?: () => void): void {
    const socket = this.socket;
    if (!socket || !this.isOpen() || !this.accepted) return;
    if (this.probing) {
      this.probing.again = true;
      return;
    }
    const id = this.ask(socket);
    if (id === null) return;
    const now = Date.now();
    const probe: Probe = {
      id,
      askedAt: now,
      again: false,
      silentMs: 0,
      lookedAt: now,
      received: null,
      timer: setTimeout(() => void look(), PROBE_LOOK_MS),
    };
    this.probing = probe;
    void this.countReceived(probe);
    const look = async () => {
      const at = Date.now();
      // A page that was frozen hears what arrived meanwhile only now.
      probe.silentMs += Math.min(at - probe.lookedAt, 2 * PROBE_LOOK_MS);
      probe.lookedAt = at;
      await this.countReceived(probe);
      if (this.probing !== probe) return;
      if (probe.silentMs >= this.probeLimit()) {
        this.endProbe();
        onDead?.();
        socket.close();
        return;
      }
      if (probe.again) {
        probe.again = false;
        probe.id = this.ask(socket) ?? probe.id;
        probe.askedAt = at;
      }
      probe.timer = setTimeout(() => void look(), PROBE_LOOK_MS);
    };
  }

  private ask(socket: MediaSocket): number | null {
    if (this.nextId > 0xffffffff) return null;
    const id = this.nextId++;
    try {
      socket.send({ op: "?", id });
    } catch {
      return null;
    }
    return id;
  }

  private probeLimit(): number {
    return Math.min(
      Math.max(MEDIA_PROBE_MS, 2 * this.roundTripMs),
      MEDIA_REQUEST_DEADLINE_MS,
    );
  }

  /** Media that arrives shows the connection works, however slow its socket. */
  private async countReceived(probe: Probe): Promise<void> {
    await this.connection
      ?.getStats()
      .then((rows) => {
        const received = rows.reduce(
          (sum, row) => sum + (row.bytesReceived ?? 0),
          0,
        );
        if (probe.received !== null && received > probe.received)
          probe.silentMs = 0;
        probe.received = received;
      })
      .catch(() => undefined);
  }

  /** Something came on the socket; `id`: the answer to that request. */
  private heard(id: number | undefined): void {
    const probe = this.probing;
    if (!probe) return;
    probe.silentMs = 0;
    if (id !== probe.id) return;
    this.roundTripMs = Date.now() - probe.askedAt;
    if (!probe.again) this.endProbe();
  }

  private endProbe(): void {
    clearTimeout(this.probing?.timer);
    this.probing = null;
  }

  isOpen(): boolean {
    return this.socket !== null && this.transportLive;
  }

  async request<K extends MediaMethod>(
    method: K,
    data: MediaRequests[K],
    deadlineEpochMs?: number,
  ): Promise<MediaResults[K]> {
    if (!this.isOpen()) throw new MediaError("connection_closed");
    if (method !== "j" && !this.accepted) throw new MediaError("join_required");
    if (this.pending.size >= OUTBOUND_CAP)
      throw new MediaError("request_overflow");
    const deadline = Math.min(
      Date.now() + MEDIA_REQUEST_DEADLINE_MS,
      deadlineEpochMs ?? Infinity,
    );
    if (!Number.isFinite(deadline) || Date.now() >= deadline)
      throw new MediaError("request_timeout");
    if (this.nextId > 0xffffffff) {
      this.socket?.close();
      throw new MediaError("request_id_exhausted");
    }
    const generation = this.generation,
      socket = this.socket;
    const requestId = this.nextId++;
    const response = await new Promise<unknown>((resolve, reject) => {
      const timer = setTimeout(
        () => {
          this.pending.delete(requestId);
          reject(new MediaError("request_timeout"));
        },
        Math.max(0, deadline - Date.now()),
      );
      const askedAt = Date.now();
      this.pending.set(requestId, {
        resolve,
        reject,
        timer,
        deadline,
        askedAt,
      });
      try {
        this.socket!.send({
          op: method,
          id: requestId,
          ...data,
        } as MediaClientFrame);
      } catch (error) {
        clearTimeout(timer);
        this.pending.delete(requestId);
        reject(
          error instanceof Error ? error : new MediaError("connection_closed"),
        );
      }
    });
    if (Date.now() >= deadline) throw new MediaError("request_timeout");
    if (
      this.generation !== generation ||
      this.socket !== socket ||
      !this.isOpen()
    )
      throw new MediaError("connection_closed");
    if (!response || typeof response !== "object" || Array.isArray(response))
      throw new MediaError("invalid_response");
    if (method === "j") {
      const joined = response as Partial<MediaResults["j"]>;
      if (joined.v !== MEDIA_VERSION) throw new MediaError("update_required");
      if (
        !uuid(joined.generation) ||
        !joined.routerRtpCapabilities ||
        typeof joined.c !== "string" ||
        typeof joined.u !== "string"
      )
        throw new MediaError("invalid_response");
      this.accepted = true;
      this.serverGeneration = joined.generation;
    }
    return response as MediaResults[K];
  }

  bind(
    socket: MediaSocket,
    onFrame: (frame: MediaServerFrame) => void,
    onTransportDead?: () => void,
  ): void {
    this.unbind?.();
    this.unbindClose?.();
    this.socket = socket;
    this.transportLive = true;
    this.accepted = false;
    this.unbind = socket.onFrame((frame) => {
      if (this.socket !== socket) return;
      this.heard("id" in frame ? frame.id : undefined);
      if (
        frame.op === "result" ||
        (frame.op === "err" && frame.id !== undefined)
      ) {
        const request = this.pending.get(frame.id!);
        if (request) {
          clearTimeout(request.timer);
          this.pending.delete(frame.id!);
          this.roundTripMs = Date.now() - request.askedAt;
          if (Date.now() >= request.deadline)
            request.reject(new MediaError("request_timeout"));
          else if (frame.op === "err") request.reject(new MediaError(frame.e));
          else request.resolve(frame.data);
        }
        // The requesting operation owns its rejection and source cleanup.
        // A late/duplicate RPC error must not become an unsolicited room error.
        return;
      }
      onFrame(frame);
    });
    this.unbindClose = socket.onClose(() => {
      if (this.socket !== socket) return;
      this.transportLive = false;
      this.socket = null;
      this.cancelPending();
      this.unbind?.();
      this.unbind = null;
      this.unbindClose = null;
      onTransportDead?.();
    });
  }

  private cancelPending(): void {
    this.endProbe();
    for (const request of this.pending.values()) {
      clearTimeout(request.timer);
      request.reject(new MediaError("connection_closed"));
    }
    this.pending.clear();
  }

  close(): void {
    // Explicitly withdraw the owned server peer before closing local resources.
    // WebSocket.close alone cannot enforce Leave against a retained receiver.
    // This final bounded frame owns no reply promise and never reuses an id.
    if (
      this.isOpen() &&
      this.accepted &&
      this.serverGeneration &&
      this.nextId <= 0xffffffff
    ) {
      try {
        this.socket!.send({ op: "l", id: this.nextId++ });
      } catch {
        /* Continue local teardown if the socket already failed. */
      }
    }
    this.generation += 1;
    this.nextId = 1;
    this.accepted = false;
    this.serverGeneration = null;
    this.transportLive = false;
    this.cancelPending();
    this.unbindClose?.();
    this.unbindClose = null;
    this.unbind?.();
    this.unbind = null;
    const socket = this.socket;
    this.socket = null;
    this.connection?.close();
    this.connection = null;
    socket?.close();
  }
}
