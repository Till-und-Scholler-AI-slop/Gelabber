import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { useRings, type Ring } from "../voice/ring.ts";
import { Avatar } from "./Avatar.tsx";
import { Button } from "./ui/Button.tsx";
import { usePresenceList } from "./ui/usePresence.ts";

const ringKey = (ring: Ring) => ring.id;

/** Who rings the user into a voice channel (GEL-202), above the message
 * popups (MessageToasts.tsx) and as one of their cards. */
export function RingNotices() {
  const t = useT(voice);
  const rings = useRings((state) => state.rings);
  const answer = useRings((state) => state.answer);
  const { entries, ref } = usePresenceList(rings, ringKey);
  return entries.map(({ key, item: ring, state }) => {
    const textId = `ring-${ring.id}`;
    return (
      <div
        key={key}
        ref={ref(key)}
        data-state={state}
        inert={state === "closed"}
        className="ui-message-toast"
      >
        <Avatar
          id={ring.from.id}
          name={ring.from.name}
          url={ring.from.avatar_url}
          decorative
        />
        <div className="ui-message-toast__body">
          <span className="ui-message-toast__where">{ring.serverName}</span>
          <span id={textId} className="ui-message-toast__request">
            {t("ring.notice", {
              name: ring.from.name,
              channel: ring.channelName,
            })}
          </span>
          <div className="ui-message-toast__actions">
            <Button
              size="sm"
              variant="primary"
              aria-describedby={textId}
              onClick={() => answer(ring, true)}
            >
              {t("ring.join")}
            </Button>
            <Button
              size="sm"
              aria-describedby={textId}
              onClick={() => answer(ring, false)}
            >
              {t("ring.later")}
            </Button>
          </div>
        </div>
      </div>
    );
  });
}
