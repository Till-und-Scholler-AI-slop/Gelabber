import { useEffect, useRef } from "react";

import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { isCallRing, useRings, type Ring } from "../voice/ring.ts";
import { Avatar } from "./Avatar.tsx";
import { HangUpIcon, PhoneIcon } from "./Icons.tsx";
import { Button } from "./ui/Button.tsx";
import { usePresenceList } from "./ui/usePresence.ts";

const ringKey = (ring: Ring) => ring.id;

/** Who rings the user into a voice channel (GEL-202) or calls them in a
 * conversation (GEL-322), above the message popups (MessageToasts.tsx) and
 * as one of their cards. */
export function RingNotices() {
  const rings = useRings((state) => state.rings);
  const { entries, ref } = usePresenceList(rings, ringKey);
  return entries.map(({ key, item: ring, state }) => (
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
      {isCallRing(ring) ? <CallBody ring={ring} /> : <RingBody ring={ring} />}
    </div>
  ));
}

function RingBody({ ring }: { ring: Ring }) {
  const t = useT(voice);
  const answer = useRings((state) => state.answer);
  const textId = `ring-${ring.id}`;
  return (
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
  );
}

/** An incoming call, a dialog that keeps nothing else from being used. It
 * takes the focus only where nothing has it: a call that comes while the
 * user types must not be answered by their next key. */
function CallBody({ ring }: { ring: Ring }) {
  const t = useT(voice);
  const answer = useRings((state) => state.answer);
  const dialog = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const active = document.activeElement;
    if (!active || active === document.body)
      dialog.current?.focus({ preventScroll: true });
  }, []);
  const textId = `ring-${ring.id}`;
  return (
    <div
      ref={dialog}
      role="alertdialog"
      aria-labelledby={textId}
      tabIndex={-1}
      className="ui-message-toast__body"
    >
      {ring.serverName ? (
        <span className="ui-message-toast__where">{ring.serverName}</span>
      ) : null}
      <span id={textId} className="ui-message-toast__request">
        {t("call.incoming", { name: ring.from.name })}
      </span>
      <div className="ui-message-toast__actions">
        <Button
          size="sm"
          variant="primary"
          icon={<PhoneIcon size={16} />}
          onClick={() => answer(ring, true)}
        >
          {t("call.accept")}
        </Button>
        <Button
          size="sm"
          icon={<HangUpIcon size={16} />}
          onClick={() => answer(ring, false)}
        >
          {t("call.decline")}
        </Button>
      </div>
    </div>
  );
}
