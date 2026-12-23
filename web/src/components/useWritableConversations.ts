import { useMemo } from "react";

import { useUserId } from "../auth/scope.ts";
import { useDms } from "../dms/queries.ts";
import {
  forwardConversations,
  type Conversation,
} from "../messages/forward.ts";
import { useReadState } from "../messages/readState.ts";
import { useServerDetails, useServers } from "../servers/queries.ts";

/** The conversations the user writes in, the one with the newest message
 * first (`forwardConversations`). */
export function useWritableConversations({
  files,
  textOnly,
}: {
  files: boolean;
  textOnly: boolean;
}): Conversation[] {
  const userId = useUserId();
  const { data: servers } = useServers();
  const details = useServerDetails((servers ?? []).map((server) => server.id));
  const { data: dms } = useDms();
  const { data: read } = useReadState();
  return useMemo(
    () =>
      forwardConversations({
        servers: servers ?? [],
        details,
        dms: dms ?? [],
        latest: new Map(
          read?.map((row) => [row.channel_id, row.latest_order ?? -1]),
        ),
        userId,
        files,
        textOnly,
      }),
    [servers, details, dms, read, userId, files, textOnly],
  );
}
