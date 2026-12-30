// The rows of the call's menus: the microphone's, the Live button's, the
// view, a picture and a person. An entry, a switch that stays with the menu
// open, and the way into a second level and back out of it.

import type { KeyboardEvent, ReactNode, Ref } from "react";

import { BackIcon, CheckIcon, ChevronIcon } from "../components/Icons.tsx";
import "../components/shell.css";
import "./room.css";

/** Up, down, Home and End walk the entries, as in any menu; from outside
 * them (a sheet's title) down goes to the first, up to the last. */
export function CallMenu({
  label,
  children,
}: {
  label?: string;
  children: ReactNode;
}) {
  return (
    <div
      role={label ? "menu" : "none"}
      aria-label={label}
      className="voice-menu"
      onKeyDown={walkEntries}
    >
      {children}
    </div>
  );
}

function walkEntries(event: KeyboardEvent<HTMLElement>): void {
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  // A slider and a list of choices keep their own arrow keys.
  if ((event.target as Element).matches("input, select")) return;
  const items = [
    ...event.currentTarget.querySelectorAll<HTMLElement>('[role^="menuitem"]'),
  ];
  if (items.length === 0) return;
  event.preventDefault();
  const at = items.indexOf(document.activeElement as HTMLElement);
  const step = event.key === "ArrowDown" ? 1 : -1;
  const next =
    event.key === "Home" || (at === -1 && step === 1)
      ? 0
      : event.key === "End" || at === -1
        ? items.length - 1
        : (at + step + items.length) % items.length;
  items[next]?.focus();
}

export function CallMenuItem({
  ref,
  icon,
  label,
  hint,
  keys,
  checked,
  toggle = false,
  onward = false,
  disabled = false,
  danger = false,
  plain = false,
  autoFocus,
  onSelect,
}: {
  ref?: Ref<HTMLButtonElement>;
  icon?: ReactNode;
  label: string;
  /** Under the name: why it cannot be chosen now. */
  hint?: string;
  /** The key that does the same. */
  keys?: string;
  /** One of several, with a check mark while it is the chosen one. */
  checked?: boolean;
  /** `checked` is a choice of its own: a press takes it back. */
  toggle?: boolean;
  /** Opens a second level. */
  onward?: boolean;
  disabled?: boolean;
  danger?: boolean;
  /** Not in a menu: an ordinary button that looks the same. */
  plain?: boolean;
  autoFocus?: boolean;
  onSelect: () => void;
}) {
  return (
    <button
      ref={ref}
      type="button"
      role={
        plain
          ? undefined
          : checked === undefined
            ? "menuitem"
            : toggle
              ? "menuitemcheckbox"
              : "menuitemradio"
      }
      aria-checked={checked}
      aria-haspopup={onward ? "menu" : undefined}
      aria-disabled={disabled || undefined}
      aria-label={label}
      aria-description={hint}
      aria-keyshortcuts={keys}
      autoFocus={autoFocus}
      onClick={disabled ? undefined : onSelect}
      className={`shell-menu-item${danger ? " is-danger" : ""}`}
    >
      {icon}
      <span className="shell-menu-label">
        {label}
        {hint || keys ? <small aria-hidden="true">{hint ?? keys}</small> : null}
      </span>
      {onward ? (
        <ChevronIcon size={14} className="shell-menu-chevron" />
      ) : checked ? (
        <CheckIcon size={16} />
      ) : null}
    </button>
  );
}

export function CallMenuSwitch({
  icon,
  label,
  on,
  role = "menuitemcheckbox",
  onChange,
}: {
  icon?: ReactNode;
  label: string;
  on: boolean;
  role?: "menuitemcheckbox" | "switch";
  onChange: (on: boolean) => void;
}) {
  return (
    <button
      type="button"
      role={role}
      aria-checked={on}
      onClick={() => onChange(!on)}
      className="shell-menu-item"
    >
      {icon}
      <span className="shell-menu-label">{label}</span>
      <span className="voice-menu-switch-track" aria-hidden="true" />
    </button>
  );
}

/** The head of a second level: its name, and a press goes back. */
export function CallMenuBack({
  label,
  plain = false,
  onBack,
}: {
  label: string;
  /** Over fields instead of a menu's entries. */
  plain?: boolean;
  onBack: () => void;
}) {
  return (
    <>
      <button
        type="button"
        role={plain ? undefined : "menuitem"}
        autoFocus
        onClick={onBack}
        className="shell-menu-item voice-menu-back"
      >
        <BackIcon size={16} />
        <span className="shell-menu-label">{label}</span>
      </button>
      <hr className="shell-menu-separator" />
    </>
  );
}
