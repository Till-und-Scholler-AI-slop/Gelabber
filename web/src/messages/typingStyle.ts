// How the account's own typing looks to others (GEL-81). The server keeps
// it and adds it to the typing it passes on.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { api, ApiError } from "../api/client.ts";
import { scopeGeneration, stampHolds, useUserId } from "../auth/scope.ts";
import type { TypingStyle } from "../ws/live.ts";

type Saved = { style: TypingStyle };

const typingStyleKey = (userId: string, generation: number) =>
  ["user", userId, generation, "typing-style"] as const;

/** The chosen style; `null` where the server has none to choose. */
async function getTypingStyle(signal: AbortSignal): Promise<Saved | null> {
  try {
    return await api<Saved>("/me/typing-style", { signal });
  } catch (error) {
    // A v0.22 server; remove in v0.24.
    if (error instanceof ApiError && error.status === 404) return null;
    throw error;
  }
}

export function useTypingStyle() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: typingStyleKey(userId, generation),
    queryFn: ({ signal }) => getTypingStyle(signal),
    enabled: userId.length > 0,
  });
}

export function useChangeTypingStyle() {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  return useMutation({
    // One after the other: the arrow keys choose faster than a save takes,
    // and the last choice is the one to keep.
    scope: { id: "typing-style" },
    mutationFn: (style: TypingStyle) =>
      api<Saved>("/me/typing-style", { method: "PUT", body: { style } }),
    onSuccess: (saved) => {
      if (stampHolds({ userId, generation }))
        client.setQueryData(typingStyleKey(userId, generation), saved);
    },
  });
}
