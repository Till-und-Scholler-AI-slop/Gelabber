// Someone's profile (ch15): a card where they were pressed, with one main
// button, a call and "Mehr", and all of it in a dialog behind it.

import { useNavigate } from "@tanstack/react-router";
import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState, type CSSProperties, type ReactNode } from "react";

import { useBlockedIds } from "../blocks/queries.ts";
import { findCachedDm } from "../dms/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { useUserId } from "../auth/scope.ts";
import type { PublicProfile } from "../auth/types.ts";
import { safeColor } from "../auth/rules.ts";
import { nameStyle, type NameStyle } from "../people/nameStyle.ts";
import type { PersonAct } from "../people/personMenuEntries.ts";
import { usePersonEntries } from "../people/usePersonEntries.ts";
import { statusLine } from "../profile/status.ts";
import type { ServerDetail } from "../servers/types.ts";
import { joinCall } from "../voice/joinChannel.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import { Avatar } from "./Avatar.tsx";
import { BotLabel } from "./BotLabel.tsx";
import { MoreIcon, PhoneIcon } from "./Icons.tsx";
import { Modal } from "./Modal.tsx";
import { PresenceAvatar } from "./PresenceAvatar.tsx";
import type { CardPerson } from "./ProfileCard.tsx";
import { useProfileAnchor } from "./profileAnchor.ts";
import { RowMenu } from "./RowMenu.tsx";
import type { MenuEntry } from "./rowMenuEntries.ts";
import { ServerTagChip } from "./ServerTagChip.tsx";
import { StyledName } from "./StyledName.tsx";
import { Button } from "./ui/Button.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import { Popover } from "./ui/Popover.tsx";
import "./personCard.css";

/** The card, then the whole profile. Without a place to stand at (opened
 * by no press) the whole profile comes at once. */
export function PersonProfile({
  open,
  title,
  onClose,
  card,
  whole,
}: {
  open: boolean;
  title: string;
  onClose: () => void;
  card: (showWhole: () => void) => ReactNode;
  whole: ReactNode;
}) {
  const anchor = useProfileAnchor(open);
  const [all, setAll] = useState(false);
  if (!open && all) setAll(false);
  const standing = open && !all && anchor !== null;
  return (
    <>
      {anchor ? (
        <Popover
          open={standing}
          onClose={onClose}
          anchor={anchor}
          label={title}
          className="person-card-popover"
        >
          {card(() => setAll(true))}
        </Popover>
      ) : null}
      <Modal open={open && !standing} title={title} onClose={onClose}>
        {whole}
      </Modal>
    </>
  );
}

/** Picture, name, username and status text, in as many lines as there is
 * something to say. */
export function PersonHead({
  id,
  person,
  shownName,
  nameStyle: style = nameStyle(person),
  presence,
  onLeave,
  children,
}: {
  id: string;
  person: CardPerson;
  shownName?: string | undefined;
  nameStyle?: NameStyle;
  presence?: PresenceStatus | undefined;
  onLeave: () => void;
  /** The card's other lines. */
  children: ReactNode;
}) {
  const t = useT(members);
  const accent = safeColor(person.accent_color);
  const status = person.deactivated ? t("deactivated") : statusLine(person);
  const face = {
    id,
    name: person.name,
    url: person.avatar_url,
    size: "md",
    decorative: true,
  } as const;
  return (
    <div
      className="person-card"
      style={accent ? ({ "--rim": accent } as CSSProperties) : undefined}
    >
      <div className="person-card__head">
        {presence && !person.bot ? (
          <PresenceAvatar
            {...face}
            status={presence}
            decoration={person.avatar_decoration}
            accent={person.accent_color}
          />
        ) : (
          <Avatar {...face} />
        )}
        <div className="person-card__who">
          <h3>
            <StyledName style={style}>{shownName ?? person.name}</StyledName>
            <BotLabel of={person} />
            {style.tag ? (
              <ServerTagChip tag={style.tag} onOpen={onLeave} />
            ) : null}
          </h3>
          {person.username ? <p>@{person.username}</p> : null}
          {status ? <p>{status}</p> : null}
        </div>
      </div>
      {children}
    </div>
  );
}

const FIRST: readonly PersonAct[] = ["unblock", "acceptFriend", "addFriend"];

/** "Nachricht", or what comes first for this person, a call and "Mehr". */
export function PersonActions({
  person,
  card,
  reading,
  server = null,
  showWhole,
  extra = [],
  onLeave,
}: {
  person: { id: string; name: string; bot?: boolean | undefined };
  /** Their profile, once it is read: what they allow. */
  card: PublicProfile | undefined;
  /** It is on its way. */
  reading: boolean;
  server?: ServerDetail | null;
  /** On the card: opens the rest, and "Mehr" unfolds in place. */
  showWhole?: () => void;
  /** Entries of the place it is shown in. */
  extra?: readonly MenuEntry[];
  onLeave?: (() => void) | undefined;
}) {
  const t = useT(members);
  const tv = useT(voice);
  const me = useUserId();
  const client = useQueryClient();
  const navigate = useNavigate();
  const blocked = useBlockedIds().has(person.id);
  const more = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const own = person.id === me;
  const entries = usePersonEntries(
    { id: person.id, name: person.name, bot: Boolean(person.bot) },
    {
      surface: server ? "member-list" : "dm",
      server,
      openProfile: () => showWhole?.(),
    },
  );
  const writes = !own && !person.bot && !blocked && card?.can_message !== false;
  const act = (wanted: PersonAct) =>
    entries.find((entry) => entry.kind === "item" && entry.act === wanted);
  const allowed = entries.filter(
    (entry) =>
      entry.kind !== "item" ||
      !(
        entry.act === "profile" ||
        entry.act === "message" ||
        (entry.act === "addFriend" && card?.can_friend === false)
      ),
  );
  const first =
    own || writes
      ? undefined
      : FIRST.map(act).find((entry) => entry && allowed.includes(entry));
  const dm = findCachedDm(client, me, person.id);
  // The whole profile's column stands in that conversation.
  const here = dm !== undefined && window.location.pathname === `/d/${dm.id}`;
  const list: MenuEntry[] = [
    ...(showWhole && !own
      ? [
          {
            kind: "item",
            label: t("profile.whole"),
            onSelect: showWhole,
          } as const,
        ]
      : []),
    ...extra,
    ...allowed.filter((entry) => entry !== first),
  ];
  const main: { label: string; run: () => void; plain?: boolean } | null = own
    ? {
        label: t("profile.edit"),
        run: () =>
          void navigate({
            to: "/settings/$area",
            params: { area: "profile" },
          }),
      }
    : writes && !here
      ? {
          label: t("profile.message"),
          run: () => {
            const entry = act("message");
            if (entry?.kind === "item") entry.onSelect();
          },
        }
      : writes && showWhole
        ? { label: t("profile.whole"), run: showWhole }
        : first?.kind === "item"
          ? {
              label: first.label,
              run: first.onSelect,
              // Lifting a block is no invitation.
              plain: first.act === "unblock",
            }
          : null;
  const leaves = own || (writes && !here);
  // Whether a stranger takes messages is not known yet, and "Nachricht" must
  // not turn into another button under a press.
  const unsure = reading && !card && writes && !dm;
  const call = writes && dm?.callable === true && !here ? dm : null;
  return (
    <>
      <div className="person-card__actions">
        {main ? (
          <Button
            variant={main.plain ? "secondary" : "primary"}
            disabled={unsure}
            onClick={() => {
              if (leaves) onLeave?.();
              main.run();
            }}
          >
            {main.label}
          </Button>
        ) : null}
        {call ? (
          <IconButton
            label={tv("call.start")}
            icon={<PhoneIcon size={18} />}
            onClick={() => {
              onLeave?.();
              void navigate({
                to: "/d/$channelId",
                params: { channelId: call.id },
              });
              joinCall({
                serverId: call.id,
                channelId: call.id,
                channelName: person.name,
                ring: true,
              });
            }}
          />
        ) : null}
        {list.length > 0 ? (
          <IconButton
            ref={more}
            label={t("profile.more")}
            icon={<MoreIcon size={18} />}
            aria-expanded={open}
            aria-haspopup={showWhole ? undefined : "menu"}
            onClick={() => setOpen((value) => !value)}
          />
        ) : null}
      </div>
      {showWhole ? (
        open ? (
          <div
            className="person-card__more"
            role="group"
            aria-label={t("profile.more")}
          >
            {list.map((entry, index) =>
              entry.kind === "item" ? (
                <button
                  key={entry.label}
                  type="button"
                  className={`shell-menu-item${entry.danger ? " is-danger" : ""}`}
                  onClick={() => {
                    if (entry.onSelect !== showWhole) onLeave?.();
                    entry.onSelect();
                  }}
                >
                  {entry.label}
                </button>
              ) : entry.kind === "separator" ? (
                <div key={index} className="shell-menu-separator" />
              ) : null,
            )}
          </div>
        ) : null
      ) : (
        <RowMenu
          open={open}
          onClose={() => setOpen(false)}
          anchor={more}
          label={person.name}
          entries={list}
          placement="bottom-end"
        />
      )}
    </>
  );
}
