import { useId, useState } from "react";

import { Avatar } from "../components/Avatar.tsx";
import { SpeakerIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { servers as serversCatalog } from "../i18n/catalogs/servers.ts";
import {
  ACTIVE_AVATARS_MAX,
  ACTIVE_CALLS_MAX,
  freshRows,
  heldRows,
  type ActiveCall,
  type ActiveRow,
} from "../voice/activeCalls.ts";
import { useCallEntry } from "../voice/useCallEntry.ts";

/**
 * "Gerade aktiv" (GEL-241): the running calls of all the user's servers,
 * each with the way in. Nothing without one. Rows keep their places while
 * the pointer or the focus is on the list.
 */
export function ActiveCalls({ calls }: { calls: ActiveCall[] }) {
  const t = useT(friendsCatalog);
  const heading = useId();
  const [all, setAll] = useState(false);
  const [pointer, setPointer] = useState(false);
  const [focus, setFocus] = useState(false);
  const [kept, setKept] = useState<ActiveRow[]>([]);
  const held = pointer || focus;
  const rows = held ? heldRows(kept, calls) : freshRows(calls);
  // A call that comes meanwhile has its place from then on, too.
  if (held && rows.length > kept.length) setKept(rows);
  const hold = (set: (on: boolean) => void) => {
    if (!held) setKept(rows);
    set(true);
  };
  if (rows.length === 0) return null;
  return (
    <section aria-labelledby={heading}>
      <h2 id={heading} className="friends-section-title">
        {t("active.title")}
      </h2>
      <ul
        className="friend-list"
        onPointerEnter={() => hold(setPointer)}
        onPointerLeave={() => setPointer(false)}
        onFocus={() => hold(setFocus)}
        onBlur={(event) => {
          if (!event.currentTarget.contains(event.relatedTarget))
            setFocus(false);
        }}
      >
        {(all ? rows : rows.slice(0, ACTIVE_CALLS_MAX)).map((row) => (
          <ActiveCallRow key={row.key} row={row} />
        ))}
      </ul>
      {rows.length > ACTIVE_CALLS_MAX ? (
        <Button
          size="sm"
          variant="ghost"
          aria-expanded={all}
          onClick={() => setAll(!all)}
        >
          {t(all ? "active.fewer" : "active.all")}
        </Button>
      ) : null}
    </section>
  );
}

function ActiveCallRow({ row }: { row: ActiveRow }) {
  const t = useT(friendsCatalog);
  const ts = useT(serversCatalog);
  const about = useId();
  const { server, channel, ended } = row;
  const entry = useCallEntry(server, channel, row.watch);
  return (
    <li className={`friend-row active-call${ended ? " is-ended" : ""}`}>
      <SpeakerIcon size={18} className="active-call__icon" />
      <span id={about} className="friend-row__name">
        <span className="active-call__channel">
          <span>{channel.name}</span>
          {row.live && !ended ? (
            <span className="active-call__live">{ts("overview.live")}</span>
          ) : null}
        </span>
        <span className="friend-row__detail">
          {server.name}
          {" · "}
          {ended
            ? t("active.ended")
            : ts("overview.callPeople", { count: row.count })}
        </span>
      </span>
      {ended ? null : (
        <ul className="active-call__people" aria-label={channel.name}>
          {row.people.slice(0, ACTIVE_AVATARS_MAX).map((person) => (
            <li key={person.user_id} title={person.name}>
              <Avatar
                id={person.user_id}
                name={person.name}
                url={person.avatar_url}
                decorative
              />
              <span className="sr-only">{person.name}</span>
            </li>
          ))}
        </ul>
      )}
      <span className="friend-row__actions">
        <Button
          size="sm"
          aria-describedby={about}
          onClick={ended ? entry.open : entry.enter}
        >
          {ended ? ts("overview.open") : entry.label}
        </Button>
      </span>
    </li>
  );
}
