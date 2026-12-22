// A group conversation's picture (GEL-311): two of its other members, one
// over the other, and how many members it has in the corner they leave
// free.

import { otherMembers } from "../dms/group.ts";
import type { Group } from "../dms/types.ts";
import { useT } from "../i18n/catalog.ts";
import { dms } from "../i18n/catalogs/dms.ts";
import { Avatar } from "./Avatar.tsx";
import { personName } from "./personName.ts";
import "../dms/groups.css";

export function GroupAvatar({
  group,
  viewer,
  className = "",
}: {
  group: Group;
  viewer: string;
  className?: string;
}) {
  const t = useT(dms);
  const others = otherMembers(group, viewer);
  // A group whose others all left shows the viewer.
  const shown = (others.length > 0 ? others : group.members).slice(0, 2);
  const count = group.members.length;
  return (
    <span
      className={`gel-group-avatar${shown.length > 1 ? " is-stacked" : ""} ${className}`}
      data-testid="group-avatar"
    >
      {shown.map((member) => (
        <Avatar
          key={member.id}
          id={member.id}
          name={personName(member)}
          url={member.avatar_url}
          decorative
        />
      ))}
      <span className="gel-group-count" title={t("group.members", { count })}>
        <span aria-hidden="true">{count}</span>
        <span className="sr-only">{t("group.members", { count })}</span>
      </span>
    </span>
  );
}
