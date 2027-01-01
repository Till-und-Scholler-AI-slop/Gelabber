// Alone in a call: who is online to be rung into it (GEL-202), each as an
// empty place with "Holen", and the way to invite someone by link.

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { Avatar } from "../components/Avatar.tsx";
import { LinkIcon } from "../components/Icons.tsx";
import { notifyError } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { memberPicture } from "../people/displayName.ts";
import { ringCandidates, ringMember } from "../servers/api.ts";
import type { ServerDetail } from "../servers/types.ts";
import { useVoiceRoster } from "./roster.ts";
import { usePresenceStore } from "../ws/live.ts";
import { ringKey, untilRingable } from "./ringing.ts";

/** More are in the dialog behind "+". */
const SHOWN = 5;

export function OnlinePeople({
  server,
  channelId,
  onInvite,
}: {
  server: ServerDetail;
  channelId: string;
  /** Opens the invite link; absent for those who may not invite. */
  onInvite?: () => void;
}) {
  const t = useT(voice);
  const client = useQueryClient();
  const me = useUserId();
  const key = ringKey(me, scopeGeneration(), channelId);
  // Only who sits in the channel may ring: the server has to know it.
  const seated = useVoiceRoster(
    (state) => state.byServer[server.id]?.[me ?? ""]?.channelId === channelId,
  );
  const { data } = useQuery({
    queryKey: [...key, "alone"],
    queryFn: ({ signal }) => ringCandidates(channelId, signal),
    enabled: seated,
    staleTime: 0,
    refetchInterval: ({ state }) => untilRingable(state.data?.members),
  });
  const ring = useMutation({
    mutationFn: (userId: string) => ringMember(channelId, userId),
    onError: (error) => notifyError(error),
    onSettled: () => client.invalidateQueries({ queryKey: key }),
  });
  const members = new Map(server.members.map((row) => [row.user_id, row]));
  const online = usePresenceStore((state) => state.byServer[server.id]);
  const people = (data?.members ?? [])
    .filter(({ user_id }) => (online?.[user_id] ?? "x") !== "x")
    .flatMap(({ user_id, retry_after }) => {
      const member = members.get(user_id);
      return member ? [{ member, asked: retry_after !== undefined }] : [];
    })
    .sort((a, b) => a.member.name.localeCompare(b.member.name))
    .slice(0, SHOWN);
  if (people.length === 0 && !onInvite) return null;
  return (
    <div className="voice-online">
      {people.length > 0 ? (
        <ul aria-label={t("ring.open")}>
          {people.map(({ member, asked }) => (
            <li key={member.user_id}>
              <Avatar
                id={member.user_id}
                name={member.name}
                url={memberPicture(member)}
                size="lg"
                decorative
              />
              <span className="voice-online-name">{member.name}</span>
              <Button
                size="sm"
                variant="ghost"
                aria-label={
                  asked ? undefined : t("ring.one", { name: member.name })
                }
                disabled={asked}
                onClick={() => ring.mutate(member.user_id)}
              >
                {t(asked ? "ring.asked" : "ring.get")}
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      {onInvite ? (
        <Button
          size="sm"
          variant="ghost"
          icon={<LinkIcon size={16} />}
          onClick={onInvite}
        >
          {t("ring.invite")}
        </Button>
      ) : null}
    </div>
  );
}
