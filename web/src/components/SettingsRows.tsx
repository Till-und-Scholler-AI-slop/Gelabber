// The one form every setting has, personal and of a server: the name on the
// left with a short line under it at most, the control on the right. Groups
// have a small heading, rarely needed ones fold. No dividers and no boxes.
//
// `setting` is the key an address names after its "#", such as
// `/settings/media#output` (pages/settingsSearch.ts): the page scrolls there
// and lights it (pages/wantedSetting.ts).

import { Link } from "@tanstack/react-router";
import { useId, type CSSProperties, type ReactNode } from "react";

import type { SettingsArea } from "../pages/settingsAreas.ts";
import { ChevronIcon } from "./Icons.tsx";
import "./settingsRows.css";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import { Select } from "./ui/Select.tsx";
import { Strip, type StripOption } from "./ui/Strip.tsx";
import { Switch } from "./ui/Switch.tsx";
import type { InlineStatusValue } from "./ui/useInlineStatus.ts";

export function SettingsGroup({
  setting,
  title,
  hint,
  children,
}: {
  setting?: string;
  /** Without one, the group is told apart by its distance alone. */
  title?: ReactNode;
  hint?: ReactNode;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <div
      className="setting-group"
      role={title ? "group" : undefined}
      aria-labelledby={title ? id : undefined}
    >
      {title ? (
        <div className="setting-group__head" data-setting={setting}>
          <h3 id={id}>{title}</h3>
          {hint ? <p className="setting-hint">{hint}</p> : null}
        </div>
      ) : null}
      {children}
    </div>
  );
}

/** One setting. With `htmlFor` the name labels that control; without, it
 * names the row as a group of controls. */
export function SettingRow({
  setting,
  label,
  hint,
  htmlFor,
  status,
  wide = false,
  children,
}: {
  setting?: string;
  label: ReactNode;
  /** One short line; the control's description where it has `htmlFor`
   * and takes `<htmlFor>-hint`. */
  hint?: ReactNode;
  htmlFor?: string;
  status?: InlineStatusValue;
  /** The control under the name, as wide as the row. */
  wide?: boolean;
  children?: ReactNode;
}) {
  const own = useId();
  const id = htmlFor ?? own;
  return (
    <div
      className={wide ? "setting-row setting-row--wide" : "setting-row"}
      data-setting={setting}
      role={htmlFor ? undefined : "group"}
      aria-labelledby={htmlFor ? undefined : `${id}-name`}
    >
      <div className="setting-row__text">
        {htmlFor ? (
          <label htmlFor={htmlFor}>{label}</label>
        ) : (
          <span id={`${id}-name`}>{label}</span>
        )}
        {hint ? (
          <span id={`${id}-hint`} className="setting-hint">
            {hint}
          </span>
        ) : null}
        {status !== undefined ? (
          <InlineStatus id={`${id}-status`} status={status} />
        ) : null}
      </div>
      {children ? <div className="setting-row__control">{children}</div> : null}
    </div>
  );
}

export function SwitchRow({
  id: given,
  setting,
  label,
  hint,
  checked,
  disabled,
  blocked,
  describedBy,
  onChange,
}: {
  id?: string;
  setting?: string;
  label: ReactNode;
  hint?: ReactNode;
  checked: boolean;
  disabled?: boolean;
  /** Cannot be turned on, for the reason in the hint: it stays in the tab
   * order, where the hint is read with it (GEL-514). */
  blocked?: boolean;
  /** A note of its own under the row. */
  describedBy?: string;
  onChange: (value: boolean) => void;
}) {
  const own = useId();
  const id = given ?? own;
  return (
    <SettingRow setting={setting} label={label} hint={hint} htmlFor={id}>
      <Switch
        id={id}
        checked={checked}
        disabled={disabled}
        aria-disabled={blocked || undefined}
        aria-describedby={hint ? `${id}-hint` : describedBy}
        onClick={(event) => {
          if (blocked) event.preventDefault();
        }}
        onChange={(event) => {
          if (!blocked) onChange(event.target.checked);
        }}
      />
    </SettingRow>
  );
}

/** One of at most three short values. */
export function StripRow<T extends string>({
  setting,
  label,
  hint,
  options,
  value,
  onChange,
}: {
  setting?: string;
  label: string;
  hint?: ReactNode;
  options: readonly StripOption<T>[];
  value: T | null;
  onChange: (value: T) => void;
}) {
  return (
    <SettingRow setting={setting} label={label} hint={hint}>
      <Strip
        label={label}
        options={options}
        value={value}
        onChange={onChange}
      />
    </SettingRow>
  );
}

/** One of four or more values, or of long ones. */
export function SelectRow<T extends string>({
  id: given,
  setting,
  label,
  hint,
  options,
  value,
  disabled,
  onChange,
  children,
}: {
  id?: string;
  setting?: string;
  label: ReactNode;
  hint?: ReactNode;
  options: readonly { value: T; label: string }[];
  value: T | undefined;
  disabled?: boolean;
  onChange: (value: T) => void;
  /** Under the field. */
  children?: ReactNode;
}) {
  const own = useId();
  const id = given ?? own;
  return (
    <SettingRow setting={setting} label={label} hint={hint} htmlFor={id}>
      <Select
        id={id}
        value={value ?? ""}
        disabled={disabled}
        aria-describedby={hint ? `${id}-hint` : undefined}
        onChange={(event) => onChange(event.target.value as T)}
      >
        {value === undefined ? <option value="" hidden /> : null}
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </Select>
      {children}
    </SettingRow>
  );
}

/** A range with its value beside it. */
export function SliderRow({
  id,
  setting,
  label,
  hint,
  min = 0,
  max,
  step,
  value,
  shown,
  mark,
  disabled,
  onChange,
  children,
}: {
  id: string;
  setting?: string;
  label: ReactNode;
  hint?: ReactNode;
  min?: number;
  max: number;
  step?: number;
  value: number;
  /** The value as text. */
  shown: string;
  /** Where the usual value lies on the track. */
  mark?: number;
  disabled?: boolean;
  onChange: (value: number) => void;
  /** Beside the value. */
  children?: ReactNode;
}) {
  const at = (value: number) =>
    `${Math.round(((value - min) / (max - min)) * 100)}%`;
  return (
    <SettingRow setting={setting} label={label} hint={hint} htmlFor={id}>
      <div className="setting-slider">
        <div
          className="setting-slider__track"
          style={
            {
              "--lr-range-value": at(value),
              "--setting-mark": mark === undefined ? undefined : at(mark),
            } as CSSProperties
          }
        >
          <input
            id={id}
            type="range"
            className="lr-range"
            min={min}
            max={max}
            step={step}
            value={value}
            disabled={disabled}
            aria-valuetext={shown}
            aria-describedby={hint ? `${id}-hint` : undefined}
            onChange={(event) => onChange(Number(event.target.value))}
          />
          {mark === undefined ? null : <i aria-hidden="true" />}
        </div>
        <output htmlFor={id}>{shown}</output>
        {children}
      </div>
    </SettingRow>
  );
}

/** Settings few people need, behind their heading; an address to one of
 * them opens it. */
export function SettingsFold({
  setting,
  title,
  value,
  open,
  children,
}: {
  setting: string;
  title: ReactNode;
  /** What is chosen in it, at a glance. */
  value?: string;
  open?: boolean;
  children: ReactNode;
}) {
  return (
    <details className="setting-fold" open={open}>
      <summary data-setting={setting}>
        <span>
          {title}
          {value ? <small className="setting-hint">{value}</small> : null}
        </span>
        <ChevronIcon size={16} />
      </summary>
      <div className="setting-fold__body">{children}</div>
    </details>
  );
}

/** The way to a page of its own. */
export function PageRow({
  setting,
  area,
  label,
  dot,
}: {
  setting?: string;
  area: SettingsArea;
  label: string;
  /** What a dot on the row says, where there is something new behind it. */
  dot?: string | false;
}) {
  return (
    <Link
      to="/settings/$area"
      params={{ area }}
      className="setting-row setting-page-row"
      data-setting={setting}
    >
      <span>{label}</span>
      {dot ? (
        <>
          <span className="sr-only">, {dot}</span>
          <span className="unread-dot" aria-hidden="true" />
        </>
      ) : null}
      <ChevronIcon size={16} />
    </Link>
  );
}
