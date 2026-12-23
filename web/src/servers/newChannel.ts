// Creating a channel (GEL-178): the name a copy starts with, whether a name
// is in use already, and where a new voice channel is shown.

import { create } from "zustand";

import { SERVER_NAME_MAX, storedName } from "./rules.ts";
import type { Channel, ChannelKind } from "./types.ts";

type Named = Pick<Channel, "id" | "name">;

/** Whether another channel than `except` is called what `raw` is saved as,
 * whatever its kind and case. */
export function nameInUse(
  raw: string,
  kind: ChannelKind,
  channels: readonly Named[],
  except?: string,
): boolean {
  const name = storedName(raw, kind).toLowerCase();
  return (
    name !== "" &&
    channels.some((ch) => ch.id !== except && ch.name.toLowerCase() === name)
  );
}

/** The name a copy of `source` starts with: "-2" after a text channel's
 * or a forum's, " 2" after a voice channel's, or the next number that is free. */
export function copyName(
  source: Pick<Channel, "name" | "kind">,
  channels: readonly Named[],
): string {
  const gap = source.kind === "voice" ? " " : "-";
  for (let n = 2; ; n += 1) {
    const end = `${gap}${n}`;
    const start = Array.from(source.name).slice(
      0,
      SERVER_NAME_MAX - end.length,
    );
    const name = start.join("") + end;
    if (!nameInUse(name, source.kind, channels)) return name;
  }
}

type NewInList = {
  /** The voice channel the channel list is to scroll to and focus. */
  wanted: string | null;
  /** The one it did, which stands out while it has the focus. */
  shown: string | null;
};
const NOTHING: NewInList = { wanted: null, shown: null };

export const useNewInList = create<NewInList>(() => NOTHING);

export const showInList = (channelId: string) =>
  useNewInList.setState({ wanted: channelId, shown: null });
export const shownInList = (channelId: string) =>
  useNewInList.setState({ wanted: null, shown: channelId });
export const endShowInList = () => useNewInList.setState(NOTHING);
