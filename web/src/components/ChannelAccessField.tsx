// A channel's role lists in "Kanal erstellen" and "Kanal bearbeiten":
// "Zugriff" (v0.10 roles, #516), and "Schreiben" or "Sprechen" (GEL-92),
// and a category's in its dialog (GEL-95). A
// field drawn like the "Kategorie" select that opens a checklist of
// everyone ("Alle Mitglieder", "Alle, die den Kanal sehen") and the
// server's roles.

import { useId, useRef, useState } from "react";

import { useT } from "../i18n/catalog.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { isPendingId } from "../servers/queries.ts";
import {
  BASE_ROLE,
  roleListSummary,
  rolesInOrder,
  toggleAccess,
  type AccessSelection,
  type RoleList,
} from "../servers/roles.ts";
import type { ServerDetail } from "../servers/types.ts";
import { ChevronIcon } from "./Icons.tsx";
import { RoleDot } from "./RoleDot.tsx";
import { Checkbox } from "./ui/Checkbox.tsx";
import { FormField } from "./ui/FormField.tsx";
import { Popover } from "./ui/Popover.tsx";
import "./channelAccess.css";

const COPY = {
  channel: {
    see: { label: "channel.accessLabel", hint: "channel.accessHint" },
    write: { label: "channel.writeLabel", hint: "channel.writeHint" },
    speak: { label: "channel.speakLabel", hint: "channel.speakHint" },
  },
  // A category's lists, which its new channels start with (GEL-95): one
  // list for who writes in its text and speaks in its voice channels.
  category: {
    see: { label: "channel.accessLabel", hint: "category.accessHint" },
    write: { label: "category.talkLabel", hint: "category.talkHint" },
    speak: { label: "category.talkLabel", hint: "category.talkHint" },
  },
} as const satisfies Record<string, Record<RoleList, object>>;

export function ChannelAccessField({
  server,
  of = "channel",
  list,
  value,
  onChange,
}: {
  server: Pick<ServerDetail, "roles">;
  /** Whose lists: a channel's, or a category's for its new channels. */
  of?: keyof typeof COPY;
  list: RoleList;
  value: AccessSelection;
  onChange: (next: AccessSelection) => void;
}) {
  const t = useT(servers);
  const tr = useT(rolesCatalog);
  const id = useId();
  const valueId = `${id}-value`;
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const roles = rolesInOrder(server);
  const held = new Set(value ?? []);
  const summary = roleListSummary(list, value, server);
  const copy = COPY[of][list];
  const label = t(copy.label);

  return (
    <FormField id={id} label={label} hint={t(copy.hint)}>
      <span className="ui-select">
        <button
          ref={button}
          id={id}
          type="button"
          className="ui-field channel-access-trigger"
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-describedby={`${valueId} ${id}-hint`}
          onClick={() => setOpen((was) => !was)}
        >
          <span id={valueId} className="channel-access-value">
            {summary}
          </span>
        </button>
        <ChevronIcon size={14} />
      </span>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={button}
        label={label}
        className="channel-access"
        matchAnchorWidth
      >
        <div className="channel-access__list">
          <Checkbox
            className="channel-access__row"
            label={
              <span className="channel-access__role">
                <RoleDot color="base" />
                {tr(list === "see" ? "base" : "everyoneWhoSees")}
              </span>
            }
            checked={value === null}
            onChange={() => onChange(toggleAccess(value, BASE_ROLE))}
          />
          {roles.map((role) => (
            <Checkbox
              key={role.id}
              className="channel-access__row"
              label={
                <span className="channel-access__role">
                  <RoleDot color={role.color} />
                  {role.name}
                </span>
              }
              checked={held.has(role.id)}
              disabled={isPendingId(role.id)}
              onChange={() => onChange(toggleAccess(value, role.id))}
            />
          ))}
        </div>
        {roles.length === 0 ? (
          <p className="channel-access__empty">{t("channel.accessNoRoles")}</p>
        ) : null}
      </Popover>
    </FormField>
  );
}
