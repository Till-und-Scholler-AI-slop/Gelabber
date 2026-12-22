// A busy voice channel in the channel list (GEL-165): overlapping avatars
// and "+n" in one row, which opens the names and folds them again.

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
  const { people, open } = row;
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
        count,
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
              />
            ))}
            <span
              className={`gel-avatar sidebar-crowd-more${hidden.some(speaks) ? " is-speaking" : ""}`}
            >
              +{hidden.length}
            </span>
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
