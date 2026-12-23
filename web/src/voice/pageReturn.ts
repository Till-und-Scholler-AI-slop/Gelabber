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
  private page: "front" | "away" | "back" = "front";
  /** The call the page was hidden in. */
  private call: Seat | null = null;
  /** The account sat in another call as well before the gateway fell silent:
   * that is no take-over. */
  private alsoElsewhere = false;
  private interrupted = false;
  private rejoined = false;
  /** The join under way is this return's own. */
  private joining = false;
  /** What is known of the account's seats after the gateway was silent:
   * nothing was asked, the socket or the roster is still to come, a seat was
   * seen that may be this device's old one, or it was answered. */
  private check: "none" | "socket" | "roster" | "seat" | "known" = "none";
  private checkTimer: ReturnType<typeof setTimeout> | undefined;
  private windowTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly hooks: PageReturnHooks) {}

  /** The call's connections wait until the account's place is known. */
  get holds(): boolean {
    return (
      this.check === "socket" ||
      this.check === "roster" ||
      this.check === "seat"
    );
  }

  hidden(): void {
    if (this.page === "away") return;
    clearTimeout(this.windowTimer);
    if (this.page === "back") {
      this.page = "away";
      return;
    }
    const { status, connection, serverId, channelId } = useVoice.getState();
    if (
      status !== "joined" ||
      !serverId ||
      !channelId ||
      (connection !== "connected" && connection !== "reconnecting")
    )
      return;
    this.page = "away";
    this.call = { serverId, channelId };
  }

  shown(): void {
    if (this.page !== "away") return;
    this.page = "back";
    this.watch();
    const gateway = this.hooks.gateway();
    if (!this.holds && this.current() && gateway.silent()) {
      this.noteSeats();
      this.wait("socket", ROSTER_WAIT_MS, this.release);
      gateway.reconnect();
    }
    this.follow();
  }

  /** The gateway is back. True: the join waits for {@link release}. */
  gatewayReady(): boolean {
    if (this.page === "front" || !this.current()) return false;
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
    if (this.check === "none" || this.check === "socket" || !self || !call)
      return;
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
    if (this.page === "front" || this.joining) return;
    const { status, connection, lostCall } = useVoice.getState();
    if (!this.current()) {
      this.forget();
      return;
    }
    if (this.page === "away" || this.holds) return;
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
      this.forget();
      this.hooks.restored();
    }
  }

  /** A call is joined: any but this return's own ends the return. */
  joins(): void {
    if (!this.joining) this.forget();
  }

  /** The return is over. */
  forget(): void {
    clearTimeout(this.checkTimer);
    clearTimeout(this.windowTimer);
    this.page = "front";
    this.call = null;
    this.alsoElsewhere = false;
    this.interrupted = false;
    this.rejoined = false;
    this.check = "none";
  }

  /** Whether the call the page was hidden in is still there, running or
   * lost. */
  private current(): boolean {
    const { status, serverId, channelId, lostCall } = useVoice.getState();
    const now = status === "joined" ? { serverId, channelId } : lostCall;
    return (
      now?.serverId === this.call?.serverId &&
      now?.channelId === this.call?.channelId
    );
  }

  /** Where the account sat as far as the last roster says. */
  private noteSeats(): void {
    const self = this.hooks.self();
    this.alsoElsewhere =
      self !== null &&
      seatElsewhere(useVoiceRoster.getState().byServer, self, this.call) !==
        null;
  }

  private watch(): void {
    clearTimeout(this.windowTimer);
    this.windowTimer = setTimeout(() => {
      if (!this.interrupted && !this.holds) this.forget();
    }, RETURN_WINDOW_MS);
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
    this.check = "known";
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
