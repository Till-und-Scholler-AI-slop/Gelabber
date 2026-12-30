// The menu of a channel, category, server or conversation in the
// navigation: opened by a right click, a held finger, Umschalt+F10 or the
// context-menu key on the entry, or by its "…" button. An entry can open a
// submenu beside the menu (inline in the phone's bottom sheet).
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";

import { pageZoom } from "../interface/zoom.ts";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { notifyError } from "./toasts.ts";
import {
  ArrowDownIcon,
  ArrowRightIcon,
  ArrowUpIcon,
  BellIcon,
  BellOffIcon,
  CheckCheckIcon,
  CheckIcon,
  ChevronIcon,
  ClockIcon,
  CloseIcon,
  CopyIcon,
  ExternalIcon,
  EyeIcon,
  FileIcon,
  FlagIcon,
  FolderIcon,
  GearIcon,
  HashIcon,
  ImageIcon,
  InfoIcon,
  KeyIcon,
  LinkIcon,
  LockIcon,
  MoreIcon,
  PencilIcon,
  PhoneIcon,
  PinIcon,
  PlusIcon,
  RotateIcon,
  SmileIcon,
  TagIcon,
  TrashIcon,
  UserIcon,
  UserPlusIcon,
  UsersIcon,
} from "./Icons.tsx";
import { RoleDot } from "./RoleDot.tsx";
import { confirmedActions } from "./confirmedActions.ts";
import { useNotificationActions } from "./notificationActions.ts";
import type { NotificationTarget } from "./notificationTarget.ts";
import {
  grouped,
  notificationChoices,
  notificationEntries,
  type FoldEntry,
  type LeafEntry,
  type MenuEntry,
  type MenuIcon,
} from "./rowMenuEntries.ts";
import { Popover, type PopoverPlacement } from "./ui/Popover.tsx";
import { POPOVER_SHEET_QUERY, submenuPosition } from "./ui/popoverPosition.ts";
import { useMediaQuery } from "./useMediaQuery.ts";
import "./shell.css";

const ICONS = {
  "check-check": CheckCheckIcon,
  check: CheckIcon,
  clock: ClockIcon,
  external: ExternalIcon,
  file: FileIcon,
  flag: FlagIcon,
  hash: HashIcon,
  image: ImageIcon,
  info: InfoIcon,
  keyboard: KeyIcon,
  more: MoreIcon,
  refresh: RotateIcon,
  user: UserIcon,
  "user-plus": UserPlusIcon,
  bell: BellIcon,
  "bell-off": BellOffIcon,
  gear: GearIcon,
  pencil: PencilIcon,
  copy: CopyIcon,
  phone: PhoneIcon,
  plus: PlusIcon,
  trash: TrashIcon,
  link: LinkIcon,
  smile: SmileIcon,
  eye: EyeIcon,
  users: UsersIcon,
  "arrow-right": ArrowRightIcon,
  "arrow-up": ArrowUpIcon,
  "arrow-down": ArrowDownIcon,
  pin: PinIcon,
  close: CloseIcon,
  folder: FolderIcon,
  lock: LockIcon,
  tag: TagIcon,
} satisfies Record<MenuIcon, unknown>;

type Look = Pick<
  FoldEntry,
  "label" | "icon" | "presence" | "hint" | "detail" | "dot"
>;

/** An entry's icon or presence, its name with the second line, and what
 * stands at its end. `describes` is the id of the hint and the detail: they
 * describe the entry and are not part of its name. */
function EntryBody({ entry, describes }: { entry: Look; describes: string }) {
  const Icon = entry.icon ? ICONS[entry.icon] : null;
  return (
    <>
      {entry.presence ? (
        <span
          className={`shell-menu-presence gel-presence-${entry.presence}`}
          aria-hidden="true"
        />
      ) : Icon ? (
        <Icon size={16} />
      ) : null}
      <span className="shell-menu-label">
        {entry.label}
        {entry.hint ? (
          <small id={`${describes}-hint`} aria-hidden="true">
            {entry.hint}
          </small>
        ) : null}
      </span>
      {entry.dot ? <span className="unread-dot" aria-hidden="true" /> : null}
      {entry.detail ? (
        <small
          id={`${describes}-detail`}
          className="shell-menu-detail"
          aria-hidden="true"
        >
          {entry.detail}
        </small>
      ) : null}
    </>
  );
}

const describedBy = (entry: Look, describes: string) =>
  [
    entry.hint ? `${describes}-hint` : "",
    entry.detail ? `${describes}-detail` : "",
  ]
    .filter(Boolean)
    .join(" ") || undefined;

/** The submenu's padding and border: its first entry meets its opener. */
const SUBMENU_INSET = 5;

/** Marks a menu or submenu and its entries; the keys move within one. */
const LEVEL = "data-menu-level";
const ITEM = "data-menu-item";

function levelItems(level: Element): HTMLElement[] {
  return [...level.querySelectorAll<HTMLElement>(`[${ITEM}]`)].filter(
    (item) => item.closest(`[${LEVEL}]`) === level,
  );
}

export function RowMenu({
  open,
  onClose,
  anchor,
  label,
  entries,
  intro,
  placement,
}: {
  open: boolean;
  onClose: () => void;
  anchor: RefObject<HTMLElement | null>;
  /** "#allgemein", a server's or a person's name. */
  label: string;
  entries: MenuEntry[];
  /** Shown above the entries, not one of them: what a tooltip would say,
   * for a touch screen. Whoever opened the menu heard it from the entry. */
  intro?: ReactNode;
  placement?: PopoverPlacement;
}) {
  const sheet = useMediaQuery(POPOVER_SHEET_QUERY);
  const hintIds = useId();
  // The submenu open now, by its index in `entries`; `focus` when a key
  // opened it, so focus moves into it; `hover` when the mouse only rests on
  // its entry, so the click that follows does not close it again.
  const [shown, setShown] = useState<{
    index: number;
    focus: boolean;
    hover?: boolean;
  } | null>(null);
  const sub = shown?.index ?? null;
  const triggers = useRef(new Map<number, HTMLButtonElement>());
  const closeSub = (focusTrigger: boolean) => {
    if (sub === null) return;
    if (focusTrigger) triggers.current.get(sub)?.focus();
    setShown(null);
  };
  const openSub = (index: number, focus: boolean) => setShown({ index, focus });
  const choose = (action: () => void) => () => {
    setShown(null);
    onClose();
    action();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const target = event.target as HTMLElement;
    const level = target.closest(`[${LEVEL}]`);
    if (!level) return;
    const items = levelItems(level);
    const at = items.indexOf(target);
    const move = (index: number) => {
      event.preventDefault();
      items[(index + items.length) % items.length]?.focus();
    };
    switch (event.key) {
      case "ArrowDown":
        return move(at + 1);
      case "ArrowUp":
        return move(at < 0 ? -1 : at - 1);
      case "Home":
        return move(0);
      case "End":
        return move(-1);
      case "ArrowRight": {
        const index = Number(target.dataset.submenu);
        if (target.dataset.submenu === undefined || Number.isNaN(index)) return;
        event.preventDefault();
        openSub(index, true);
        return;
      }
      case "ArrowLeft":
        if (level.getAttribute(LEVEL) !== "sub") return;
        event.preventDefault();
        closeSub(true);
        return;
    }
  };

  return (
    <Popover
      open={open}
      onClose={() => {
        setShown(null);
        onClose();
      }}
      anchor={anchor}
      label={label}
      placement={placement}
      role="menu"
      className="shell-row-menu"
      onEscape={() => {
        if (sub === null) return false;
        closeSub(true);
        return true;
      }}
    >
      {intro ? (
        <div className="shell-row-menu-intro" aria-hidden="true">
          {intro}
        </div>
      ) : null}
      <div
        role="none"
        className="shell-row-menu-list"
        {...{ [LEVEL]: "" }}
        onKeyDown={onKeyDown}
      >
        {entries.map((entry, index) =>
          entry.kind === "submenu" ? (
            <div role="none" key={entry.label} className="shell-submenu-host">
              <button
                ref={(element) => {
                  if (element) triggers.current.set(index, element);
                  else triggers.current.delete(index);
                }}
                type="button"
                role="menuitem"
                aria-haspopup="menu"
                aria-expanded={sub === index}
                aria-describedby={describedBy(entry, `${hintIds}-${index}`)}
                data-submenu={index}
                className="shell-menu-item"
                onPointerEnter={(event) => {
                  if (event.pointerType === "mouse" && !sheet)
                    setShown({ index, focus: false, hover: true });
                }}
                onClick={(event) =>
                  sub === index && !shown?.hover && event.detail > 0
                    ? setShown(null)
                    : // A key (Enter, Space) opens it with focus inside.
                      openSub(index, event.detail === 0)
                }
                {...{ [ITEM]: "" }}
              >
                <EntryBody entry={entry} describes={`${hintIds}-${index}`} />
                <ChevronIcon size={14} className="shell-menu-chevron" />
              </button>
              {sub === index ? (
                <Submenu
                  label={entry.label}
                  inline={sheet}
                  focusFirst={shown?.focus ?? false}
                >
                  {entry.entries.map((child, childIndex) => (
                    <Entry
                      key={childIndex}
                      entry={child}
                      choose={choose}
                      onPointerEnter={() => {}}
                    />
                  ))}
                </Submenu>
              ) : null}
            </div>
          ) : (
            <Entry
              // Two people may share a name (GEL-149).
              key={
                entry.kind === "separator"
                  ? `separator-${index}`
                  : `${index}-${entry.label}`
              }
              entry={entry}
              choose={choose}
              onPointerEnter={() => {
                if (!sheet) setShown(null);
              }}
            />
          ),
        )}
      </div>
    </Popover>
  );
}

function Entry({
  entry,
  choose,
  onPointerEnter,
}: {
  entry: LeafEntry | FoldEntry;
  choose: (action: () => void) => () => void;
  onPointerEnter: () => void;
}) {
  const describes = useId();
  if (entry.kind === "separator")
    return <hr className="shell-menu-separator" />;
  if (entry.kind === "fold")
    return (
      <Fold entry={entry} choose={choose} onPointerEnter={onPointerEnter} />
    );
  if (entry.kind === "check")
    return (
      <button
        type="button"
        role="menuitemcheckbox"
        aria-checked={entry.checked}
        className="shell-menu-item"
        onClick={entry.onSelect}
        onPointerEnter={onPointerEnter}
        {...{ [ITEM]: "" }}
      >
        <span className="shell-menu-label">{entry.label}</span>
        {entry.checked ? <CheckIcon size={16} /> : null}
      </button>
    );
  if (entry.kind === "radio")
    return (
      <button
        type="button"
        role="menuitemradio"
        aria-checked={entry.checked}
        aria-describedby={describedBy(entry, describes)}
        className="shell-menu-item"
        onClick={choose(entry.onSelect)}
        onPointerEnter={onPointerEnter}
        {...{ [ITEM]: "" }}
      >
        {entry.swatch ? <RoleDot color={entry.swatch} /> : null}
        <EntryBody entry={entry} describes={describes} />
        {entry.checked ? <CheckIcon size={16} /> : null}
      </button>
    );
  // A disabled entry stays in the arrow keys' way, as menus do, but does
  // nothing. Hint and detail are its description, not part of its name.
  return (
    <button
      type="button"
      role="menuitem"
      aria-describedby={describedBy(entry, describes)}
      aria-disabled={entry.disabled || undefined}
      className={`shell-menu-item${entry.danger ? " is-danger" : ""}`}
      onClick={entry.disabled ? undefined : choose(entry.onSelect)}
      onPointerEnter={onPointerEnter}
      {...{ [ITEM]: "" }}
    >
      <EntryBody entry={entry} describes={describes} />
      {entry.action ? (
        <span className="shell-menu-action">{entry.action}</span>
      ) : null}
    </button>
  );
}

/** An entry that unfolds others below itself; → and ← do it too. */
function Fold({
  entry,
  choose,
  onPointerEnter,
}: {
  entry: FoldEntry;
  choose: (action: () => void) => () => void;
  onPointerEnter: () => void;
}) {
  const describes = useId();
  const [open, setOpen] = useState(false);
  const { checked } = entry;
  return (
    <>
      <button
        type="button"
        role={checked === undefined ? "menuitem" : "menuitemradio"}
        aria-checked={checked}
        aria-expanded={open}
        aria-describedby={describedBy(entry, describes)}
        className="shell-menu-item is-fold"
        onClick={() => setOpen(!open)}
        onKeyDown={(event) => {
          if (event.key !== (open ? "ArrowLeft" : "ArrowRight")) return;
          event.preventDefault();
          event.stopPropagation();
          setOpen(!open);
        }}
        onPointerEnter={onPointerEnter}
        {...{ [ITEM]: "" }}
      >
        <EntryBody entry={entry} describes={describes} />
        {checked ? <CheckIcon size={16} /> : null}
        <ChevronIcon size={14} className="shell-menu-chevron" />
      </button>
      {open ? (
        <div role="group" aria-label={entry.label} className="shell-menu-fold">
          {entry.entries.map((child, index) => (
            <Entry
              key={index}
              entry={child}
              choose={choose}
              onPointerEnter={onPointerEnter}
            />
          ))}
        </div>
      ) : null}
    </>
  );
}

/** A submenu beside its menu, or inline under its entry in a sheet. */
function Submenu({
  label,
  inline,
  focusFirst,
  children,
}: {
  label: string;
  inline: boolean;
  /** Focus moves into it (a key opened it). */
  focusFirst: boolean;
  children: ReactNode;
}) {
  const panel = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = panel.current;
    // Right after the entry that opened it.
    const trigger = element?.previousElementSibling;
    if (!element || !trigger) return;
    if (focusFirst) levelItems(element)[0]?.focus();
    if (inline) return;
    // Beside the menu, again after the menu moves (Popover places it first).
    const place = () => {
      const menu = trigger.closest(".ui-popover") ?? trigger;
      const position = submenuPosition(
        menu.getBoundingClientRect(),
        trigger.getBoundingClientRect(),
        { width: element.offsetWidth, height: element.offsetHeight },
        { width: window.innerWidth, height: window.innerHeight },
        SUBMENU_INSET,
        pageZoom(element),
      );
      element.style.top = `${position.top}px`;
      element.style.left = `${position.left}px`;
    };
    place();
    // An entry that unfolds makes it taller.
    const grows = new ResizeObserver(place);
    grows.observe(element);
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      grows.disconnect();
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [inline, focusFirst]);
  return (
    <div
      ref={panel}
      role="menu"
      aria-label={label}
      className={inline ? "shell-submenu is-inline" : "shell-submenu ui-float"}
      {...{ [LEVEL]: "sub" }}
    >
      {children}
    </div>
  );
}

/** The notification entries of `target`, whose changes confirm themselves. */
export function useNotificationEntries(
  target: NotificationTarget,
  onSettings?: () => void,
): MenuEntry[] {
  const actions = confirmedActions(target, useNotificationActions(target));
  return notificationEntries(
    target,
    onSettings ? { ...actions, openSettings: onSettings } : actions,
    (what) => (error) => notifyError(error, what),
  );
}

/**
 * The notification entries of a server, channel or conversation: mark it
 * read, and "Benachrichtigungen". `lead` comes before them (joining a voice
 * channel) and `extra` after them (managing a channel), each set apart by a
 * line.
 */
export function NotificationRowMenu({
  target,
  anchor,
  onClose,
  lead = [],
  everyday = [],
  extra = [],
  onSettings,
  intro,
  label = target.name,
}: {
  target: NotificationTarget;
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
  lead?: MenuEntry[];
  /** In the notifications' own group, after them. */
  everyday?: MenuEntry[];
  extra?: MenuEntry[];
  /** Above the entries (RowMenu's `intro`). */
  intro?: ReactNode;
  /** Opens the dialog another way, e.g. after the phone drawer closed. */
  onSettings?: () => void;
  /** The menu's name, where the target's alone does not say enough. */
  label?: string;
}) {
  const entries = useNotificationEntries(target, onSettings);
  return (
    <RowMenu
      open
      onClose={onClose}
      anchor={anchor}
      label={label}
      intro={intro}
      entries={grouped<MenuEntry>(lead, [...entries, ...everyday], extra)}
    />
  );
}

/** The bell's menu: `target`'s levels, muting it, and the dialog. */
export function NotificationMenu({
  target,
  anchor,
  open,
  onClose,
}: {
  target: NotificationTarget;
  anchor: RefObject<HTMLElement | null>;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(shell);
  const actions = confirmedActions(target, useNotificationActions(target));
  return (
    <RowMenu
      open={open}
      onClose={onClose}
      anchor={anchor}
      label={t("rowMenu.notifications")}
      placement="bottom-end"
      entries={notificationChoices(
        target,
        actions,
        (saved) =>
          void saved.catch((error: unknown) =>
            notifyError(error, t("rowMenu.notSaved")),
          ),
      )}
    />
  );
}
