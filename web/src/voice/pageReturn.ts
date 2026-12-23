// GEL-350: the page comes back in a call after a phone's system paused it.
// Its connections may be gone, and the user may have taken the call over on
// another device meanwhile (GEL-304), which only the old socket was told.
// Whether the call was interrupted is read from its connection, never from
// silence: people who are muted send nothing either.

import type { SigEvent } from "../ws/protocol.ts";
import { useVoiceRoster } from "./roster.ts";
import { seatElsewhere } from "./seatElsewhere.ts";
import { useVoice, type LostCall } from "./voiceStore.ts";

/** How long after the page came back a connection found dead still counts as
 * the pause's doing: the browser notices it only by and by. */
export const RETURN_WINDOW_MS = 30_000;
/** How long the call waits for the gateway, then for the voice roster that
 * says where the account sits, before it goes on without the answer. */
export const ROSTER_WAIT_MS = 15_000;
/** Longer than the server keeps the seat of a socket that died (10 s of
 * silence, a lease of 5 s): a seat still there is another device's. */
export const SEAT_GONE_MS = 20_000;
/** How long after the answer another server's roster still belongs to it: the
 * server sends them within a pass or two of a second each. A later one says
 * that the account joined another call as well, which ends nothing. */
export const LATE_ROSTER_MS = 5_000;

export type PageReturnHooks = {
  self: () => string | null;
  gateway: () => { silent(): boolean; reconnect(): void };
  /** The gateway's join and a lost media connection, both held back until
   * the account's place was known. */
  resume: () => void;
  /** The media connection is gone: again now, with a fresh retry budget. */
  rebuild: () => void;
  rejoin: (call: LostCall) => void;
  /** The account sits in a call on another device: this one ends.
   * `seated`: the gateway was told of this device's seat again already. */
  movedAway: (seated: boolean) => void;
  /** The interrupted call is connected again. */
  restored: () => void;
};

type Seat = { serverId: string; channelId: string };

export class PageReturn {
  /** Hidden; back, and still finding out what became of the call; or in
   * front with nothing to find out. */
  private page: "front" | "away" | "back" = "front";
  /** The call that runs while the page is hidden, or that it came back to. */
  private call: Seat | null = null;
  /** The account sat in another call as well before the gateway fell silent:
   * that is no take-over. */
  private alsoElsewhere = false;
  private interrupted = false;
  private rejoined = false;
  /** The join under way is this return's own. */
  private joining = false;
  /** What is known of the account's seats after the gateway was silent:
   * nothing is asked, the socket or the roster is still to come, or a seat
   * was seen that may be this device's old one. */
  private check: "none" | "socket" | "roster" | "seat" = "none";
  /** Until when a roster still belongs to the answer. A time, not a timer:
   * a hidden page's timers run late. */
  private answerUntil = 0;
  private checkTimer: ReturnType<typeof setTimeout> | undefined;
  private windowTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly hooks: PageReturnHooks) {}

  /** The call's connections wait until the account's place is known. */
  get holds(): boolean {
    return this.check !== "none";
  }

  hidden(): void {
    clearTimeout(this.windowTimer);
    this.page = "away";
    this.track();
  }

  shown(): void {
    if (this.page !== "away") return;
    this.page = "back";
    this.track();
    if (!this.call) return;
    this.watch();
    const gateway = this.hooks.gateway();
    if (!this.holds && gateway.silent()) {
      this.noteSeats();
      this.wait("socket", ROSTER_WAIT_MS, this.release);
      gateway.reconnect();
    }
    this.follow();
  }

  /** The gateway is back. True: the join waits for {@link release}. */
  gatewayReady(): boolean {
    this.track();
    if (!this.call) return false;
    if (!this.holds) {
      if (!this.hooks.gateway().silent()) return false;
      this.noteSeats();
    }
    this.wait("roster", ROSTER_WAIT_MS, this.release);
    return true;
  }

  /** The voice roster of a server or conversation, or someone who left it. */
  onSig(event: SigEvent): void {
    const self = this.hooks.self();
    const call = this.call;
    const answers = this.holds
      ? this.check !== "socket"
      : Date.now() < this.answerUntil;
    if (!answers || !self || !call) return;
    if (event.t === "l") {
      if (
        this.check === "seat" &&
        event.u === self &&
        event.c === call.channelId
      )
        this.release();
      return;
    }
    if (event.t !== "r") return;
    const seats = (event.snap ?? []).filter((entry) => entry.u === self);
    if (
      !this.alsoElsewhere &&
      seats.some((seat) => seat.c !== call.channelId)
    ) {
      this.moveAway();
      return;
    }
    if (event.s !== call.serverId || !this.holds) return;
    if (!seats.some((seat) => seat.c === call.channelId)) this.release();
    else if (this.check !== "seat")
      this.wait("seat", SEAT_GONE_MS, this.moveAway);
  }

  /** The call's state changed, or the page came back to it. */
  follow(): void {
    if (this.joining) return;
    this.track();
    if (!this.call) return;
    const { status, connection, lostCall } = useVoice.getState();
    if (this.page === "away") {
      // The rejoin worked: the next pause gets its own.
      if (connection === "connected") this.rejoined = false;
      return;
    }
    if (this.holds) return;
    if (lostCall) {
      // Another tab took the seat: joining again would take it back.
      if (this.rejoined || lostCall.cause === "seatConflict") {
        this.forget();
        return;
      }
      this.interrupted = true;
      this.rejoined = true;
      this.joining = true;
      this.hooks.rejoin(lostCall);
      this.joining = false;
      return;
    }
    if (status !== "joined") return;
    if (connection === "reconnecting") {
      if (this.interrupted) return;
      this.interrupted = true;
      this.hooks.rebuild();
    } else if (connection === "connected" && this.interrupted) {
      this.interrupted = false;
      // The return ends here, or with the last roster that may still answer.
      const late = this.answerUntil - Date.now();
      if (late > 0) this.watch(late);
      else this.forget();
      this.hooks.restored();
    }
  }

  /** A call is joined: any but this return's own ends the return. */
  joins(): void {
    if (!this.joining) this.forget();
  }

  /** The return is over. A page still hidden stays so, for the call that
   * runs next. */
  forget(): void {
    clearTimeout(this.checkTimer);
    clearTimeout(this.windowTimer);
    if (this.page === "back") this.page = "front";
    this.call = null;
    this.alsoElsewhere = false;
    this.interrupted = false;
    this.rejoined = false;
    this.check = "none";
    this.answerUntil = 0;
  }

  /** Keeps to the call that runs: another one, or none, ends what was known
   * of the last, and a hidden page takes up the new one. */
  private track(): void {
    if (this.call && this.current(this.call)) return;
    this.forget();
    const { status, serverId, channelId } = useVoice.getState();
    if (this.page === "away" && status === "joined" && serverId && channelId)
      this.call = { serverId, channelId };
  }

  /** Whether `call` is still there, running or lost. */
  private current(call: Seat): boolean {
    const { status, serverId, channelId, lostCall } = useVoice.getState();
    const now = status === "joined" ? { serverId, channelId } : lostCall;
    return now?.serverId === call.serverId && now.channelId === call.channelId;
  }

  /** Where the account sat as far as the last roster says. */
  private noteSeats(): void {
    const self = this.hooks.self();
    this.alsoElsewhere =
      self !== null &&
      seatElsewhere(useVoiceRoster.getState().byServer, self, this.call) !==
        null;
  }

  private watch(ms = RETURN_WINDOW_MS): void {
    clearTimeout(this.windowTimer);
    this.windowTimer = setTimeout(() => {
      if (!this.interrupted && !this.holds) this.forget();
    }, ms);
  }

  private wait(
    check: "socket" | "roster" | "seat",
    ms: number,
    then: () => void,
  ): void {
    clearTimeout(this.checkTimer);
    this.check = check;
    this.checkTimer = setTimeout(then, ms);
  }

  private readonly release = (): void => {
    clearTimeout(this.checkTimer);
    this.check = "none";
    this.answerUntil = Date.now() + LATE_ROSTER_MS;
    // What was held back shows only now whether it connects.
    if (this.page === "back") this.watch();
    this.hooks.resume();
    this.follow();
  };

  private readonly moveAway = (): void => {
    const seated = !this.holds;
    this.forget();
    this.hooks.movedAway(seated);
  };
}
