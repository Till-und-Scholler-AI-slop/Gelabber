import { channelOrder } from "../servers/rows.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";

/** The voice channels an event can be in, as the sidebar orders them. */
export const voiceChannels = (server: ServerDetail): Channel[] =>
  channelOrder(server).filter((channel) => channel.kind === "voice");
