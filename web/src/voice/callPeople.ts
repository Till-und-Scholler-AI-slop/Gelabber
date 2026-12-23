import { useUserId } from "../auth/scope.ts";
import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { compareNames } from "../i18n/format.ts";
import { memberPicture } from "../people/displayName.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import type { ServerDetail } from "../servers/types.ts";
import { EMPTY_OCCUPANCY, useVoiceRoster } from "./roster.ts";
import { useSpeakingUsers } from "./speaking.ts";
import { showsMuted, useVoice } from "./voiceStore.ts";

/** Who sits in a call and who speaks, by name: for the call bar and the
 * call view. */
export function useCallPeople(
  server: ServerDetail | undefined,
  serverId: string,
  channelId: string,
) {
  const t = useT(texts);
  const voice = useVoice();
  const self = useUserId();
  const occupancy = useVoiceRoster(
    (s) => s.byServer[serverId] ?? EMPTY_OCCUPANCY,
  );
  const speaking = useSpeakingUsers(serverId, channelId);
  const shownPerson = useShownPerson();
  const members = new Map(
    (server?.members ?? []).map((member) => [member.user_id, member]),
  );
  return Object.entries(occupancy)
    .filter(([, flags]) => flags.channelId === channelId)
    .map(([id, flags]) => {
      const own = id === self;
      const deafened = own ? voice.deafened : flags.deafened;
      const muted = own ? showsMuted(voice) : flags.muted;
      const member = members.get(id);
      const account = member?.name ?? t("people.someone");
      return {
        id,
        own,
        name: shownPerson({ id, name: account }).name,
        initials: account,
        url: member ? memberPicture(member) : null,
        muted,
        deafened,
        speaking: speaking[id] === true && !muted && !deafened,
      };
    })
    .sort((a, b) => compareNames(a.name, b.name));
}
