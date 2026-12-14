// What a server lets the user do in its voice channels (GEL-84), decided in
// one place: the session holds the call to it, the controls show it.
// `speak` lets the microphone be captured and sent, `camera` the camera;
// without `voice_activity` the microphone opens only by push-to-talk there,
// whatever the user chose, and the choice itself stays as it was.

import { useSyncExternalStore } from "react";

import { queryClient, queryScopeUser } from "../queryClient.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { can } from "../servers/permissions.ts";
import { readServer, serverKeys } from "../servers/queries.ts";
import type { Server } from "../servers/types.ts";
import type { VoiceInputMode } from "./pushToTalk.ts";
import { useMediaSettings } from "./settings.ts";
import { useVoice } from "./voiceStore.ts";

type Membership = Pick<Server, "role" | "permissions">;

export type VoicePolicy = {
  /** The microphone may be captured and sent (`speak`). */
  speak: boolean;
  /** The camera may be turned on (`camera`). */
  camera: boolean;
  /** The server lets the microphone open by voice activity
   * (`voice_activity`). */
  voiceActivity: boolean;
  /** How the microphone opens here: the user's choice, push-to-talk where
   * voice activity is not allowed. */
  input: VoiceInputMode;
};

/** The policy of `server` for a user who chose `chosen`. A server not known
 * (yet) allows everything, as before these flags: its API and media server
 * refuse what it does not allow, and the policy follows once it is read. */
export function voicePolicy(
  server: Membership | undefined,
  chosen: VoiceInputMode,
): VoicePolicy {
  const voiceActivity = !server || can(server, "voice_activity");
  return {
    speak: !server || can(server, "speak"),
    camera: !server || can(server, "camera"),
    voiceActivity,
    input: voiceActivity ? chosen : "ptt",
  };
}

/** The signed-in user's membership of `serverId` as the cache holds it: the
 * server's detail, else its entry in the list. */
export function knownMembership(
  serverId: string | null,
): Membership | undefined {
  const userId = queryScopeUser();
  if (!serverId || !userId) return undefined;
  return (
    readServer(queryClient, userId, serverId) ??
    queryClient
      .getQueryData<Server[]>(serverKeys.list(userId, scopeGeneration()))
      ?.find((server) => server.id === serverId)
  );
}

/** The policy of the server the call is in. */
export function callVoicePolicy(): VoicePolicy {
  return voicePolicy(
    knownMembership(useVoice.getState().serverId),
    useMediaSettings.getState().voiceInput,
  );
}

/** Calls `listener` whenever a server's cached detail or the list changes;
 * returns the unsubscribe. */
export function onServerCacheChange(listener: () => void): () => void {
  return queryClient.getQueryCache().subscribe((event) => {
    if (event.query.queryKey[3] === "servers") listener();
  });
}

/** The policy of `serverId`, by default the call's server, followed as the
 * cache and the user's choice change. Reads the cache only: it never loads
 * a server. */
export function useVoicePolicy(serverId?: string): VoicePolicy {
  const callServer = useVoice((s) => s.serverId);
  const id = serverId ?? callServer;
  const read = () => knownMembership(id);
  const membership = useSyncExternalStore(onServerCacheChange, read, read);
  const chosen = useMediaSettings((s) => s.voiceInput);
  return voicePolicy(membership, chosen);
}
