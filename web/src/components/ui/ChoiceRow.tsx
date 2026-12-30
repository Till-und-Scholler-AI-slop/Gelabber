import type { InputHTMLAttributes, ReactNode, Ref } from "react";

import { CheckIcon } from "../Icons.tsx";
import "./ui.css";

type ChoiceRowProps = Omit<InputHTMLAttributes<HTMLInputElement>, "type"> & {
  /** Radios of one choice share a `name`; arrow keys move between them. */
  name: string;
  label: ReactNode;
  /** Only where the label cannot stand alone; muted behind it. */
  description?: ReactNode;
  ref?: Ref<HTMLInputElement>;
};

/** One of several: a row from edge to edge, the chosen one with a band and a
 * check mark. Several go in `Choices`. */
export function ChoiceRow({
  label,
  description,
  className,
  ...input
}: ChoiceRowProps) {
  return (
    <label className={["ui-choice", className].filter(Boolean).join(" ")}>
      <input type="radio" {...input} />
      <span className="ui-choice__text">
        {label}
        {description ? <small>{description}</small> : null}
      </span>
      <CheckIcon size={16} className="ui-choice__check" />
    </label>
  );
}

/** The rows of one choice, named by the words over them. */
export function Choices({
  legend,
  legendHidden = false,
  className,
  children,
}: {
  legend: string;
  /** For assistive technology only, where the title says it already. */
  legendHidden?: boolean;
  className?: string;
  children: ReactNode;
}) {
  return (
    <fieldset className={["ui-choices", className].filter(Boolean).join(" ")}>
      <legend className={legendHidden ? "sr-only" : "ui-section"}>
        {legend}
      </legend>
      {children}
    </fieldset>
  );
}
