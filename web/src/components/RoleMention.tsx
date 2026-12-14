import { useRef, useState, type CSSProperties } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import type { MentionRole } from "../messages/mentions.ts";
import { paletteColor, roleColorVar } from "../servers/roles.ts";
import { RoleName } from "./RoleDot.tsx";
import { Popover } from "./ui/Popover.tsx";

/** A role mentioned with effect (GEL-107): a chip in its colour, or a
 * neutral one for a role without colour (GEL-323), that opens the role's
 * name and how many members hold it. */
export function RoleMention({
  role,
  own,
  interactive,
}: {
  role: MentionRole;
  own: boolean;
  interactive: boolean;
}) {
  const t = useT(chat);
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const color = paletteColor(role.color);
  const chip = {
    className: `lr-mention lr-mention--role${own ? " is-me" : ""}`,
    style: (color
      ? { "--role-color": roleColorVar(color) }
      : {}) as CSSProperties,
  };
  const label = <RoleName color={color}>@{role.name}</RoleName>;
  if (!interactive) return <span {...chip}>{label}</span>;
  return (
    <>
      <button
        ref={anchor}
        type="button"
        {...chip}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={(event) => {
          // Not a click on the message row.
          event.stopPropagation();
          setOpen((was) => !was);
        }}
      >
        {label}
      </button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label={role.name}
        className="lr-role-card"
      >
        <p className="lr-role-card__name">
          <RoleName color={color}>{role.name}</RoleName>
        </p>
        <p className="lr-role-card__count">
          {t("mention.roleMembers", { count: role.holders.length })}
        </p>
      </Popover>
    </>
  );
}
