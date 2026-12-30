import {
  useContext,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import { NameMenu } from "./messagePaneContext.ts";
import { ChevronIcon } from "./Icons.tsx";
import { NotificationRowMenu } from "./RowMenu.tsx";
import type { NotificationTarget } from "./notificationTarget.ts";
import type { MenuEntry } from "./rowMenuEntries.ts";
import { copyLink } from "./copyLink.ts";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";

/** A conversation's name in its header, which opens the conversation's menu.
 * Plain text in a header without a message pane: a voice stage. */
export function ConversationName({ name }: { name: string }) {
  const menu = useContext(NameMenu);
  return menu ? <NameButton name={name} menu={menu} /> : name;
}

/** The menu of a name: drawn while it is open. */
export type NameMenuOf = (at: {
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
}) => ReactNode;

export function NameButton({
  name,
  menu: Menu,
}: {
  name: string;
  menu: NameMenuOf;
}) {
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        ref={anchor}
        type="button"
        className="lr-name-button"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((was) => !was)}
        onContextMenu={(event) => {
          event.preventDefault();
          setOpen(true);
        }}
      >
        <span>{name}</span>
        <ChevronIcon size={14} />
      </button>
      {open ? <Menu anchor={anchor} onClose={() => setOpen(false)} /> : null}
    </>
  );
}

/** What every conversation's name offers: read, mute, notifications, its
 * link, and `extra`. */
export function ConversationMenu({
  target,
  path,
  extra = [],
  anchor,
  onClose,
}: {
  target: NotificationTarget;
  path: string;
  extra?: readonly MenuEntry[];
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
}) {
  const t = useT(shell);
  return (
    <NotificationRowMenu
      target={target}
      anchor={anchor}
      onClose={onClose}
      extra={[
        {
          kind: "item",
          label: t("rowMenu.copyLink"),
          icon: "link",
          onSelect: () => void copyLink(path),
        },
        ...extra,
      ]}
    />
  );
}
