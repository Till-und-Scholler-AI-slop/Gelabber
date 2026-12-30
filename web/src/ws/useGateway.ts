// Connect the singleton gateway while a user is signed in, and keep its
// subscribe set owned by one authenticated coordinator (survives /settings).

import { useCallback, useEffect, useMemo, useState } from "react";
import { useParams } from "@tanstack/react-router";
import { useShallow } from "zustand/react/shallow";

import { ApiError } from "../api/client.ts";
import { scopeGeneration } from "../auth/scope.ts";
import {
  checkSession,
  forgetSessionEnd,
  isSessionEndReason,
  noteSessionEnd,
  rereadAccount,
} from "../auth/session.ts";
import { useDms } from "../dms/queries.ts";
import type { Conversation } from "../dms/types.ts";
import { isDmTopic } from "../messages/notify.ts";
import { useReadState, type ReadState } from "../messages/readState.ts";
import { useOpenServer, useServers } from "../servers/queries.ts";
import type { Server, ServerDetail } from "../servers/types.ts";
import { setLiveNoticeServers } from "../voice/liveNoticeServers.ts";
import { resumeCall, useVoice } from "../voice/session.ts";
import { getGateway, type Gateway } from "./client.ts";
import { topicKey, type Topic } from "./protocol.ts";
import { useLiveBridge } from "./useLive.ts";
import { useRealtimeBridge } from "./useRealtime.ts";
import { holdsPosts } from "../servers/holdsPosts.ts";

/** Keeps the signed-in session in step with the socket. */
export function followSession(gateway: Gateway): () => void {
  // A 401 handshake (session ended elsewhere) only shows as a close.
  const offRefused = gateway.onRefused(() => void checkSession());
  // The server says why it ended the session (GEL-83): the sign-in
  // page shows that, once the check confirms the session is gone.
  const offEnded = gateway.onSessionEnded((reason) => {
    noteSessionEnd(isSessionEndReason(reason) ? reason : "expired");
    void checkSession();
  });
  const offReady = gateway.onReady(forgetSessionEnd);
  const offCaughtUp = gateway.onCaughtUp(() => void rereadAccount());
  return () => {
    offRefused();
    offEnded();
    offReady();
    offCaughtUp();
  };
}

export function useGatewaySession(userId: string | null): void {
  const generation = scopeGeneration();
  useEffect(() => {
    const gateway = getGateway();
    if (userId) {
      const unfollow = followSession(gateway);
      gateway.start();
      // After a reload, the call this tab was in (GEL-290). The join waits
      // for the gateway as any join does.
      resumeCall(userId);
      return () => {
        unfollow();
        gateway.resetSession();
      };
    }
    gateway.resetSession();
    return undefined;
  }, [userId, generation]);
}

/** Deduped topic list; first entry for a key wins. */
export function mergeTopics(...groups: Topic[][]): Topic[] {
  const topics: Topic[] = [];
  const seen = new Set<string>();
  const add = (topic: Topic) => {
    const key = topicKey(topic);
    if (seen.has(key)) return;
    seen.add(key);
    topics.push(topic);
  };
  for (const group of groups) {
    for (const topic of group) add(topic);
  }
  return topics;
}

/** Server channel, or a DM whose protocol `s` is the channel id. */
export function workspaceTopics(
  serverId: string | undefined,
  channelId: string | undefined,
): Topic[] {
  const topics: Topic[] = [];
  if (serverId) {
    topics.push({ s: serverId });
    if (channelId) topics.push({ s: serverId, c: channelId });
  } else if (channelId) {
    topics.push({ s: channelId, c: channelId });
  }
  return topics;
}

/** The channels of the remembered server + every known DM. A voice channel
 * has a chat too (GEL-211); a forum has none, and its topic is followed only
 * while it is open (GEL-272). */
export function notificationTopics(
  server: ServerDetail | undefined,
  dms: Conversation[] | undefined,
): Topic[] {
  const topics: Topic[] = [];
  if (server) {
    topics.push({ s: server.id });
    for (const channel of server.channels) {
      if (!holdsPosts(channel.kind))
        topics.push({ s: server.id, c: channel.id });
    }
  }
  for (const dm of dms ?? []) {
    topics.push({ s: dm.id, c: dm.id });
  }
  return topics;
}

/** The forum posts the user follows (GEL-272), in every server: their
 * replies notify. */
export function postTopics(rows: readonly ReadState[] | undefined): Topic[] {
  return (rows ?? []).flatMap((row) =>
    row.forum_id !== undefined && row.server_id !== null
      ? [{ s: row.server_id, c: row.channel_id }]
      : [],
  );
}

/**
 * The server topic of every listed server (GEL-173): the gateway sends a
 * server's voice roster and Lives only to sockets subscribed to it, and the
 * rail marks calls and Lives on every tile. A blocked server refuses the
 * subscribe, so it has none.
 */
export function railTopics(servers: readonly Server[] | undefined): Topic[] {
  return (servers ?? [])
    .filter((server) => !server.blocked)
    .map((server) => ({ s: server.id }));
}

/** Keep voice signaling reachable outside the workspace layout. */
export function mediaContextTopics(input: {
  status: string;
  serverId: string | null;
  channelId: string | null;
}): Topic[] {
  const topics: Topic[] = [];
  if (input.status === "joined" && input.serverId && input.channelId) {
    // A conversation is no server of its own: its call has one topic.
    if (!isDmTopic(input.serverId, input.channelId))
      topics.push({ s: input.serverId });
    topics.push({ s: input.serverId, c: input.channelId });
  }
  return topics;
}

type SessionInput = {
  serverId: string | undefined;
  channelId: string | undefined;
  /** The open or remembered server. */
  server: ServerDetail | undefined;
  dms: Conversation[] | undefined;
  voice: Parameters<typeof mediaContextTopics>[0];
};

/** The view, what notifies and the call: what a client subscribed before
 * the rail followed every server. */
export function viewTopics(input: SessionInput): Topic[] {
  return mergeTopics(
    workspaceTopics(input.serverId, input.channelId),
    notificationTopics(input.server, input.dms),
    mediaContextTopics(input.voice),
  );
}

/** Everything a signed-in client subscribes: the view, what notifies, the
 * call, every server on the rail and the posts the user follows. */
export function sessionTopics(
  input: SessionInput & {
    servers: readonly Server[] | undefined;
    /** The unread rows. */
    reads?: readonly ReadState[];
  },
): Topic[] {
  return mergeTopics(
    viewTopics(input),
    railTopics(input.servers),
    postTopics(input.reads),
  );
}

/**
 * The servers whose Lives are announced: those of `viewTopics`. The rail's
 * subscribes (GEL-173) bring every server's Lives for its markers; a toast,
 * a system notification or the cue stays where it was before them.
 */
export function liveNoticeServers(input: SessionInput): string[] {
  return viewTopics(input)
    .filter((topic) => !topic.c)
    .map((topic) => topic.s);
}

/**
 * Single owner of `setTopics` while signed in. Survives /settings by keeping
 * the last workspace server id in session memory. Mount only when authenticated.
 */
export function useAuthenticatedSubscriptions(): void {
  const generation = scopeGeneration();
  const params = useParams({ strict: false });
  const routeServerId = params.serverId;
  const routeChannelId = params.channelId;
  const [rememberedServerId, setRememberedServerId] = useState<
    string | undefined
  >();

  // Remember the last workspace server across /settings (no serverId in URL).
  if (routeServerId && routeServerId !== rememberedServerId) {
    setRememberedServerId(routeServerId);
  }

  const effectiveServerId = routeServerId ?? rememberedServerId;
  const { data: dms } = useDms();
  const { data: servers } = useServers();
  const { data: reads } = useReadState();
  const { data: server, error: serverError } = useOpenServer(
    effectiveServerId,
    routeChannelId,
    { raw: true },
  );

  const serverGone =
    serverError instanceof ApiError &&
    (serverError.code === "not_found" ||
      serverError.code === "forbidden" ||
      serverError.code === "server_blocked");
  if (serverGone && rememberedServerId && !routeServerId) {
    setRememberedServerId(undefined);
  }

  const voice = useVoice(
    useShallow((state) => ({
      status: state.status,
      serverId: state.serverId,
      channelId: state.channelId,
    })),
  );

  const topics = useMemo(
    () =>
      sessionTopics({
        serverId: routeServerId,
        channelId: routeChannelId,
        server,
        dms,
        voice,
        servers,
        reads,
      }),
    [routeServerId, routeChannelId, server, dms, voice, servers, reads],
  );

  const topicKeyStr = topics
    .map((topic) => topicKey(topic))
    .sort()
    .join("|");

  // Every listed server is subscribed; a Live is announced only on these.
  const noticeServers = useMemo(
    () =>
      liveNoticeServers({
        serverId: routeServerId,
        channelId: routeChannelId,
        server,
        dms,
        voice,
      }),
    [routeServerId, routeChannelId, server, dms, voice],
  );
  useEffect(() => {
    setLiveNoticeServers(noticeServers);
    return () => setLiveNoticeServers([]);
  }, [noticeServers, generation]);

  useEffect(() => {
    getGateway().setTopics(topics);
    // No setTopics([]) on unmount — /settings must keep the union. Logout
    // clears via useGatewaySession.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- topicKeyStr stands in for topics
  }, [topicKeyStr, generation]);

  useLiveBridge();
  const clearRememberedServer = useCallback((serverId: string) => {
    setRememberedServerId((current) =>
      current === serverId ? undefined : current,
    );
  }, []);
  useRealtimeBridge(routeServerId, clearRememberedServer, routeChannelId);
}
