// What a moderator does to someone in a voice channel (GEL-145), behind
// "Moderieren" in the menu of their place: mute or deafen them for everyone
// or lift it, move them to another voice channel, or disconnect them.
// VoiceRoom offers it only to a holder of `moderate_members` who outranks
// them (mayModerate, as for kick and ban), never on the own place; the
// server checks again. The stage follows what the gateway then says, not
// the answer.

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { notifyError } from "../components/toasts.ts";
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
import { CallMenuBack, CallMenuItem } from "./callMenu.tsx";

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
  onBack,
  onDone,
}: {
  moderation: VoiceModeration;
  userId: string;
  modMuted: boolean;
  modDeafened: boolean;
  onBack: () => void;
  /** The menu closes: the action is on its way. */
  onDone: () => void;
}) {
  const t = useT(voice);
  const [moving, setMoving] = useState(false);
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
  if (moving)
    return (
      <>
        <CallMenuBack
          label={t("moderation.moveTo")}
          onBack={() => setMoving(false)}
        />
        {targets.map((id) => (
          <CallMenuItem
            key={id}
            label={names.get(id)!}
            onSelect={() => run(() => moveVoice(server.id, userId, id))}
          />
        ))}
      </>
    );
  return (
    <>
      <CallMenuBack label={t("moderation.title")} onBack={onBack} />
      <CallMenuItem
        label={t(modMuted ? "moderation.unmute" : "moderation.mute")}
        onSelect={() =>
          run(() => muteVoice(server.id, userId, { muted: !modMuted }))
        }
      />
      <CallMenuItem
        label={t(modDeafened ? "moderation.undeafen" : "moderation.deafen")}
        onSelect={() =>
          run(() => muteVoice(server.id, userId, { deafened: !modDeafened }))
        }
      />
      <CallMenuItem
        label={t("moderation.moveTo")}
        hint={
          destinations.data && targets.length === 0
            ? t("moderation.noTarget")
            : undefined
        }
        onward
        disabled={targets.length === 0}
        onSelect={() => setMoving(true)}
      />
      <CallMenuItem
        label={t("moderation.disconnect")}
        danger
        onSelect={() => run(() => disconnectVoice(server.id, userId))}
      />
    </>
  );
}
