// A voice channel's people in one row of the channel list, where they are
// many (GEL-165) or the user wants avatars only (GEL-182): overlapping
// avatars and "+n", which open the names and fold them again.

import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { useSpeakingUsers } from "../voice/speaking.ts";
import { Avatar } from "./Avatar.tsx";
import { ChevronIcon, LiveIcon } from "./Icons.tsx";
import { ROW_ITEM } from "./rowKeys.ts";
import {
  CROWD_AVATARS,
  silenced,
  toggleCrowd,
  type CrowdRow,
} from "./voiceRows.ts";
import { memberPicture } from "../people/displayName.ts";
import { useShownPerson } from "../people/shownPerson.ts";

export function VoiceCrowdRow({
  row,
  serverId,
  stop,
  hintId,
}: {
  row: CrowdRow;
  serverId: string;
  /** Whether this row holds the list's Tab stop. */
  stop: boolean;
  hintId: string | undefined;
}) {
  const t = useT(shell);
  const users = useSpeakingUsers(serverId, row.channelId);
  const shown = useShownPerson();
  const { people, open, named } = row;
  const nameOf = ({ member }: (typeof people)[number]) =>
    shown({ id: member.user_id, name: member.name }).name;
  const speaks = ({ member, flags }: (typeof people)[number]) =>
    users[member.user_id] === true && !silenced(flags);
  const count = t("rail.callCount", { count: people.length });
  const speaking = people.filter(speaks).length;
  const live = people.some((person) => person.live);
  const hidden = people.slice(CROWD_AVATARS);
  return (
    <button
      type="button"
      className="sidebar-participant sidebar-crowd"
      title={t(open ? "participants.fold" : "participants.open")}
      aria-label={[
        named && !open ? `${count}: ${people.map(nameOf).join(", ")}` : count,
        speaking > 0 ? t("participants.speaking", { count: speaking }) : null,
        live ? "Live" /* i18n-ok */ : null,
      ]
        .filter(Boolean)
        .join(", ")}
      aria-expanded={open}
      aria-describedby={hintId}
      tabIndex={stop ? 0 : -1}
      onClick={() => toggleCrowd(row.channelId)}
      {...ROW_ITEM}
    >
      {open ? (
        <>
          {count}
          <ChevronIcon size={14} className="sidebar-crowd-fold" />
        </>
      ) : (
        <>
          <span className="sidebar-crowd-faces">
            {people.slice(0, CROWD_AVATARS).map((person) => (
              <Avatar
                key={person.key}
                id={person.member.user_id}
                name={person.member.name}
                url={memberPicture(person.member)}
                className={speaks(person) ? "is-speaking" : ""}
                decorative
                title={named ? nameOf(person) : undefined}
              />
            ))}
            {hidden.length > 0 ? (
              <span
                className={`gel-avatar sidebar-crowd-more${hidden.some(speaks) ? " is-speaking" : ""}`}
                title={named ? hidden.map(nameOf).join(", ") : undefined}
              >
                +{hidden.length}
              </span>
            ) : null}
          </span>
          {live ? (
            <span className="sidebar-participant-live">
              <LiveIcon size={13} />
            </span>
          ) : null}
        </>
      )}
    </button>
  );
}
