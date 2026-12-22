// Which server tag the account wears (GEL-98): `GET` and
// `PUT /api/me/server-tag`. Only while the directory is on, as without it
// no tag shows.

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { api } from "../api/client.ts";
import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
} from "../auth/scope.ts";
import type { ServerTag } from "../people/serverTag.ts";
import { directoryKeys, useDirectoryStatus } from "./queries.ts";

/** A tag the account may wear, with the server it belongs to. */
export type ServerTagChoice = ServerTag & {
  name: string;
  icon_url: string | null;
};

export type ServerTagChoices = {
  /** Whose tag the account chose. Not among `tags` while that server's tag
   * does not show: then nobody sees it. */
  server_id: string | null;
  tags: ServerTagChoice[];
};

const PATH = "/me/server-tag";

/** The tags of the account's servers and the one it wears. `staleTime` 0
 * reads them again on every opening, such as after leaving a server. */
export function useServerTagChoices(staleTime = 60_000) {
  const userId = useUserId();
  const enabled = useDirectoryStatus().data?.enabled === true;
  return useQuery({
    queryKey: directoryKeys.tag(userId, scopeGeneration()),
    queryFn: ({ signal }) => api<ServerTagChoices>(PATH, { signal }),
    enabled: userId.length > 0 && enabled,
    staleTime,
    // A v0.28 server has no such route: no choice (remove in v0.30).
    retry: false,
  });
}

/** The tag the account wears, for its own name in direct messages; on a
 * server its member row has it. */
export function useOwnServerTag(): ServerTag | null {
  const { data } = useServerTagChoices();
  return data?.tags.find((tag) => tag.server_id === data.server_id) ?? null;
}

/** Saves at once; `null` wears none. */
export function useChooseServerTag() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (serverId: string | null) =>
      api<ServerTagChoices>(PATH, {
        method: "PUT",
        body: { server_id: serverId },
      }),
    onMutate: () => takeStamp(),
    onSuccess: (choices, _serverId, stamp) => {
      if (stampHolds(stamp))
        client.setQueryData(
          directoryKeys.tag(stamp.userId, stamp.generation),
          choices,
        );
    },
    onError: (_error, _serverId, stamp) => {
      if (stampHolds(stamp))
        void client.invalidateQueries({
          queryKey: directoryKeys.tag(stamp.userId, stamp.generation),
        });
    },
  });
}
