// What a server made from a layout has (GEL-142): the short list on a
// starter layout's card, and the whole structure behind a template link.

import { useT } from "../i18n/catalog.ts";
import { roles as roleTexts } from "../i18n/catalogs/roles.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { layoutGroups } from "../servers/layout.ts";
import { PERMISSIONS } from "../servers/permissions.ts";
import { starterName } from "../servers/starterNames.ts";
import type { Layout } from "../servers/types.ts";
import { HashIcon, LockIcon, SpeakerIcon } from "./Icons.tsx";
import { RoleDot } from "./RoleDot.tsx";
import "./layoutPreview.css";

function ChannelName({ channel }: { channel: Layout["channels"][number] }) {
  const Icon = channel.kind === "voice" ? SpeakerIcon : HashIcon;
  return (
    <>
      <Icon size={14} />
      <span className="layout-name">
        {starterName(channel.name, channel.starter_key)}
      </span>
    </>
  );
}

/** Its channels and the names of its roles, in a line or two. */
export function LayoutSummary({ layout }: { layout: Layout }) {
  const t = useT(servers);
  return (
    <span className="layout-summary">
      <span className="layout-summary__channels">
        {layout.channels.map((channel, index) => (
          <span key={index} className="layout-channel">
            <ChannelName channel={channel} />
          </span>
        ))}
      </span>
      {layout.roles.length > 0 ? (
        <span>
          {t("layout.roleNames", {
            names: layout.roles.map((role) => role.name).join(", "),
          })}
        </span>
      ) : null}
    </span>
  );
}

/** Every channel under its category, and every role with what it may do. */
export function LayoutPreview({ layout }: { layout: Layout }) {
  const t = useT(servers);
  const ts = useT(serverSettings);
  const tr = useT(roleTexts);
  const lock = (
    <span role="img" aria-label={tr("limitedLabel")}>
      <LockIcon size={12} />
    </span>
  );
  return (
    <div
      className="layout-preview"
      role="group"
      aria-label={t("template.title")}
      // A long one scrolls, with the arrow keys too.
      tabIndex={0}
    >
      <h2>{t("layout.channels")}</h2>
      {layoutGroups(layout).map(({ category, channels }, index) => (
        <div key={index}>
          {category ? (
            <h3>
              {starterName(category.name, category.starter_key)}
              {category.seen_by ? lock : null}
            </h3>
          ) : null}
          <ul>
            {channels.map((channel, place) => (
              <li key={place} className="layout-channel">
                <ChannelName channel={channel} />
                {channel.seen_by ? lock : null}
              </li>
            ))}
          </ul>
        </div>
      ))}
      {layout.roles.length > 0 ? (
        <>
          <h2>{t("layout.roles")}</h2>
          <ul>
            {layout.roles.map((role) => (
              <li key={role.name} className="layout-role">
                <RoleDot color={role.color} />
                <span>
                  {role.icon ? `${role.icon} ` : null}
                  {role.name}
                  {role.permissions.length > 0 ? (
                    <small>
                      {PERMISSIONS.filter(({ id }) =>
                        role.permissions.includes(id),
                      )
                        .map(({ key }) => ts(`permission.${key}.label`))
                        .join(", ")}
                    </small>
                  ) : null}
                </span>
              </li>
            ))}
          </ul>
        </>
      ) : null}
    </div>
  );
}
