// Changing one's seat in the room view (GEL-205). The server decides who
// sits where and tells everyone in the channel (roster.ts).

import { notify } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { getGateway } from "../ws/client.ts";
import type { ErrFrame } from "../ws/protocol.ts";

/** The reason (`r`) of an `err` frame that refuses a seat. */
export const SEAT_REFUSED = "voice_seat";

export function takeSeat(
  serverId: string,
  channelId: string,
  seat: number,
): void {
  const gateway = getGateway();
  if (gateway.status !== "open") {
    notify(translate(texts, "room.seatRefused"));
    return;
  }
  gateway.send({ op: "sig", t: "seat", s: serverId, c: channelId, seat });
}

export function onSeatRefused(err: ErrFrame): void {
  // `conflict`: someone else was faster, and is seen sitting there.
  if (err.r !== SEAT_REFUSED || err.e === "conflict") return;
  notify(
    translate(
      texts,
      err.e === "rate_limited" ? "room.seatLimited" : "room.seatRefused",
    ),
  );
}
