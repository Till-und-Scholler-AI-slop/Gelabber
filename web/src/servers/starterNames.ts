// The channels and categories every new server starts with carry a
// `starter_key` until someone renames them (GEL-115). Each reader sees their
// names in the language of the interface; the API sends the stored name
// beside the key. Rows of a server are translated as they arrive (api.ts),
// so everything that reads `name` shows and searches the translated one.

import type { QueryClient } from "@tanstack/react-query";

import { USER_SCOPE } from "../queryClient.ts";
import { translate } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { useLocale } from "../i18n/locale.ts";
import { useVoice } from "../voice/voiceStore.ts";
import type { ServerDetail } from "./types.ts";

const STARTER_NAME = {
  text_channels: "starter.textChannels",
  general: "starter.general",
  voice_channels: "voiceHeading",
  living_room: "starter.livingRoom",
} as const;

/** The name to show for a channel or category with this key; the stored
 * name without one, or with one only a newer server knows. */
export function starterName(
  stored: string,
  key: string | null | undefined,
): string {
  return key && Object.hasOwn(STARTER_NAME, key)
    ? translate(servers, STARTER_NAME[key as keyof typeof STARTER_NAME])
    : stored;
}

export function withStarterName<
  T extends { name: string; starter_key?: string | null },
>(row: T): T {
  const name = starterName(row.name, row.starter_key);
  return name === row.name ? row : { ...row, name };
}

export const withStarterNames = (detail: ServerDetail): ServerDetail => ({
  ...detail,
  categories: detail.categories.map(withStarterName),
  channels: detail.channels.map(withStarterName),
});

/** Renames the starter channels of the servers already read, and the one of
 * the call, whenever the interface's language changes. Returns the
 * unsubscribe. */
export function followStarterNames(client: QueryClient): () => void {
  return useLocale.subscribe((state, previous) => {
    if (state.locale === previous.locale) return;
    client.setQueriesData<ServerDetail>(
      {
        predicate: ({ queryKey }) =>
          queryKey[0] === USER_SCOPE &&
          queryKey[3] === "servers" &&
          queryKey[4] === "detail",
      },
      (detail) => detail && withStarterNames(detail),
    );
    const { serverId, channelId } = useVoice.getState();
    if (!serverId || !channelId) return;
    const channel = client
      .getQueriesData<ServerDetail>({
        predicate: ({ queryKey }) =>
          queryKey[0] === USER_SCOPE &&
          queryKey[3] === "servers" &&
          queryKey[4] === "detail" &&
          queryKey[5] === serverId,
      })
      .flatMap(([, detail]) => detail?.channels ?? [])
      .find((row) => row.id === channelId);
    if (channel?.starter_key) useVoice.setState({ channelName: channel.name });
  });
}
