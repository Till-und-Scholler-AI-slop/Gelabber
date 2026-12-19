// Every channel the reader's client knows, by id (GEL-338): those of the
// servers it has loaded. The API lists only channels the reader sees, so a
// channel hidden from them has no name here.

import { useQueries, useQuery, type QueryClient } from "@tanstack/react-query";

import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { usePreviewLens } from "./preview.ts";
import { serverKeys } from "./queries.ts";
import type { Channel, Server, ServerDetail } from "./types.ts";

const NONE: readonly Channel[] = [];

/** The known channels, drawn again when one changes. `wanted` false: none,
 * for text without a channel in it. Loads nothing by itself. */
export function useKnownChannels(wanted = true): readonly Channel[] {
  const userId = useUserId();
  const generation = scopeGeneration();
  const lens = usePreviewLens();
  const { data: servers } = useQuery<Server[]>({
    queryKey: serverKeys.list(userId, generation),
    enabled: false,
  });
  const ids = wanted ? (servers ?? []).map((server) => server.id) : [];
  return useQueries({
    queries: ids.map((id) => ({
      queryKey: serverKeys.detail(userId, generation, id),
      enabled: false,
    })),
    combine: (results) =>
      results.length === 0
        ? NONE
        : results.flatMap(({ data }) =>
            data ? lens(data as ServerDetail).channels : [],
          ),
  });
}

/** The known channels now, outside a component. */
export function knownChannels(
  client: QueryClient,
  userId: string,
  generation: number,
): readonly Channel[] {
  return client
    .getQueriesData<ServerDetail>({
      queryKey: [...serverKeys.all(userId, generation), "detail"],
    })
    .flatMap(([, detail]) => detail?.channels ?? []);
}
