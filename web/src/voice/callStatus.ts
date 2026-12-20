// The status line of a voice channel (GEL-162): who may set or clear it,
// and what a refused change says. The server decides; it keeps the line with
// the call and drops it when the last person leaves.

import { notify } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { can } from "../servers/permissions.ts";
import { previewing } from "../servers/preview.ts";
import type { Server } from "../servers/types.ts";
import { getGateway } from "../ws/client.ts";
import type { ErrFrame } from "../ws/protocol.ts";
import type { ServerCalls, VoiceFlags } from "./roster.ts";

/** In characters, as the server counts them. */
export const CALL_STATUS_MAX = 100;

/** The reason (`r`) of an `err` frame that refuses a status. */
export const STATUS_REFUSED = "voice_status";

/** What `self` may do with the status of `channelId`. Whoever sits there, on
 * any device, sets and clears it; those who manage channels or moderate
 * members clear it from outside. Nothing on a v0.24 server, which sends no
 * `calls` (remove in v0.26), nor in a role preview (GEL-110). */
export function statusRights(
  server: Pick<Server, "id" | "role" | "permissions">,
  channelId: string,
  seats: Readonly<Record<string, Pick<VoiceFlags, "channelId">>>,
  calls: ServerCalls | undefined,
  self: string | undefined,
): { set: boolean; clear: boolean } {
  if (!calls || !self || previewing(server.id))
    return { set: false, clear: false };
  const inside = seats[self]?.channelId === channelId;
  const manages =
    can(server, "manage_channels") || can(server, "moderate_members");
  return {
    set: inside,
    clear: Boolean(calls[channelId]?.status) && (inside || manages),
  };
}

/** Sets the status, or clears it with a blank one. */
export function sendCallStatus(
  serverId: string,
  channelId: string,
  text: string,
): void {
  const gateway = getGateway();
  if (gateway.status !== "open") {
    notify(translate(texts, "callStatus.refused"));
    return;
  }
  const line = text.trim();
  gateway.send({
    op: "vst",
    s: serverId,
    c: channelId,
    ...(line && { text: line }),
  });
}

export function onStatusRefused(err: ErrFrame): void {
  if (err.r !== STATUS_REFUSED) return;
  notify(
    translate(
      texts,
      err.e === "rate_limited" ? "callStatus.limited" : "callStatus.refused",
    ),
  );
}
