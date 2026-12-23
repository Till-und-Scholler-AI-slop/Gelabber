import { Avatar } from "../components/Avatar.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import type { ServerDetail } from "../servers/types.ts";
import { useCallRing } from "./callRing.ts";
import { EMPTY_OCCUPANCY, useVoiceRoster } from "./roster.ts";

/** Whom the user's own call in this conversation rings, and what became of
 * it (GEL-322). Whoever is in the call is on the stage, not here. */
export function CalledPeople({ place }: { place: ServerDetail }) {
  const t = useT(voice);
  const call = useCallRing((state) => state.call);
  const seats = useVoiceRoster((s) => s.byServer[place.id] ?? EMPTY_OCCUPANCY);
  const shown = useShownPerson();
  if (call?.channelId !== place.id) return null;
  const called = place.members.filter(
    ({ user_id: id }) => call.people[id] && !seats[id],
  );
  if (called.length === 0) return null;
  return (
    <ul className="voice-called" aria-label={t("call.calledPeople")}>
      {called.map(({ user_id: id, name, avatar_url }) => {
        const state = call.people[id];
        return (
          <li key={id} className="voice-call-person">
            <Avatar id={id} name={name} url={avatar_url} decorative />
            <strong>{shown({ id, name }).name}</strong>
            <small role="status">
              {state === "declined"
                ? t("call.declined")
                : state === "limited"
                  ? t("call.justCalled")
                  : call.ringing
                    ? t("call.ringing")
                    : t("call.noAnswer")}
            </small>
          </li>
        );
      })}
    </ul>
  );
}
