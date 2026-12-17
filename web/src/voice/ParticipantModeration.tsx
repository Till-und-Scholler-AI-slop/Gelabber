// What a moderator does to someone in a voice channel (GEL-145), in the
// menu of their tile: mute or deafen them for everyone or lift it, move
// them to another voice channel, or disconnect them. VoiceRoom offers it
// only to a holder of `moderate_members` who outranks them (mayModerate, as
// for kick and ban), never on the own tile; the server checks again. The
// tiles follow what the gateway then says, not the answer.

import { useId } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { notifyError } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import {
  disconnectVoice,
  moveVoice,
  muteVoice,
  voiceDestinations,
} from "../servers/api.ts";
import { serverKeys } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";

/** Where the member sits, for a moderator who may act on them. */
export type VoiceModeration = {
  server: Pick<ServerDetail, "id" | "channels">;
  /** The voice channel the member is in. */
  channelId: string;
};

export function ParticipantModeration({
  moderation: { server, channelId },
  userId,
  modMuted,
  modDeafened,
  onDone,
}: {
  moderation: VoiceModeration;
  userId: string;
  modMuted: boolean;
  modDeafened: boolean;
  /** The menu closes: the action is on its way. */
  onDone: () => void;
}) {
  const t = useT(voice);
  const moveId = useId();
  const client = useQueryClient();
  const me = useUserId();
  const destinations = useQuery({
    queryKey: [
      "user",
      me,
      scopeGeneration(),
      "voiceDestinations",
      server.id,
      userId,
    ],
    queryFn: ({ signal }) => voiceDestinations(server.id, userId, signal),
    staleTime: 0,
  });
  const act = useMutation({
    mutationFn: (action: () => Promise<unknown>) => action(),
    onError: (error) => notifyError(error),
    onSuccess: () =>
      void client.invalidateQueries({
        queryKey: serverKeys.audit(me, scopeGeneration(), server.id),
      }),
  });
  const run = (action: () => Promise<unknown>) => {
    act.mutate(action);
    onDone();
  };
  const names = new Map(server.channels.map((c) => [c.id, c.name]));
  const targets = (destinations.data?.channel_ids ?? []).filter(
    (id) => id !== channelId && names.has(id),
  );
  const entry = "voice-participant-profile";
  return (
    <>
      <Button
        size="sm"
        variant="ghost"
        className={entry}
        onClick={() =>
          run(() => muteVoice(server.id, userId, { muted: !modMuted }))
        }
      >
        {t(modMuted ? "moderation.unmute" : "moderation.mute")}
      </Button>
      <Button
        size="sm"
        variant="ghost"
        className={entry}
        onClick={() =>
          run(() => muteVoice(server.id, userId, { deafened: !modDeafened }))
        }
      >
        {t(modDeafened ? "moderation.undeafen" : "moderation.deafen")}
      </Button>
      {targets.length > 0 ? (
        <div role="group" aria-labelledby={moveId}>
          <span id={moveId} className="voice-participant-section">
            {t("moderation.moveTo")}
          </span>
          {targets.map((id) => (
            <Button
              key={id}
              size="sm"
              variant="ghost"
              className={entry}
              onClick={() => run(() => moveVoice(server.id, userId, id))}
            >
              {names.get(id)}
            </Button>
          ))}
        </div>
      ) : null}
      <Button
        size="sm"
        variant="ghost"
        className={`${entry} is-danger`}
        onClick={() => run(() => disconnectVoice(server.id, userId))}
      >
        {t("moderation.disconnect")}
      </Button>
    </>
  );
}
